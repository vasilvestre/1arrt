//! `/socket`: the Jellyfin WebSocket every client keeps open for events.
//!
//! A socket names its session with `?api_key=<token>` or a token header, and
//! only receives broadcasts addressed to that session or to everyone
//! (`JellyfinState::publish_to`). When it closes, its SyncPlay membership ends.

use super::sessions;
use super::{Event, JellyfinState};
use axum::{
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use serde_json::json;

pub(super) async fn ws_upgrade(State(state): State<JellyfinState>, mut req: Request) -> Response {
    let key = req
        .headers()
        .get("Sec-WebSocket-Key")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
        .to_string();
    let accept = ws_accept(&key);
    let session = socket_session(&req);
    let on_upgrade = req.extensions_mut().remove::<hyper::upgrade::OnUpgrade>();
    let events = state.events.subscribe();

    if let Some(on_upgrade) = on_upgrade {
        tokio::spawn(async move {
            if let Ok(upgraded) = on_upgrade.await {
                let io = hyper_util::rt::TokioIo::new(upgraded);
                handle_ws(io, events, session, state).await;
            }
        });
    }

    Response::builder()
        .status(StatusCode::SWITCHING_PROTOCOLS)
        .header("Upgrade", "websocket")
        .header("Connection", "Upgrade")
        .header("Sec-WebSocket-Accept", accept)
        .body(axum::body::Body::empty())
        .unwrap()
}

fn ws_accept(key: &str) -> String {
    use base64::Engine;
    use sha1::{Digest, Sha1};
    let mut hasher = Sha1::new();
    hasher.update(key.as_bytes());
    hasher.update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let hash = hasher.finalize();
    base64::engine::general_purpose::STANDARD.encode(hash)
}

/// Which session a `/socket` client claims. Jellyfin Web passes `api_key`;
/// other clients send the token as a header. Absent, the socket gets broadcasts
/// addressed to everyone.
fn socket_session(req: &Request) -> Option<String> {
    let from_query = req.uri().query().and_then(|query| {
        query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            matches!(
                key.to_ascii_lowercase().as_str(),
                "api_key" | "apikey" | "token"
            )
            .then(|| value.to_string())
        })
    });
    from_query.or_else(|| sessions::auth_token(req.headers()))
}

async fn handle_ws(
    io: hyper_util::rt::TokioIo<hyper::upgrade::Upgraded>,
    mut events: tokio::sync::broadcast::Receiver<Event>,
    session: Option<String>,
    state: JellyfinState,
) {
    #[cfg(not(feature = "syncplay"))]
    let _ = (&state, &session);
    use tokio::io::AsyncWriteExt;
    let (mut reader, mut writer) = tokio::io::split(io);
    let mut ticker = tokio::time::interval(std::time::Duration::from_secs(30));

    // Tell the client how often the server sends keepalives.
    write_text(
        &mut writer,
        &json!({"MessageType": "ForceKeepAlive", "Data": 30}),
    )
    .await;

    loop {
        tokio::select! {
            frame = read_frame(&mut reader) => {
                match frame {
                    Some((opcode, payload)) => match opcode {
                        0x8 => {
                            let _ = writer.write_all(&[0x88, 0x00]).await;
                            let _ = writer.flush().await;
                            break;
                        }
                        0x9 => write_frame(&mut writer, 0xA, &payload).await,
                        0x1 | 0x2 => write_frame(&mut writer, opcode, &payload).await,
                        _ => {}
                    },
                    None => break,
                }
            }
            ev = events.recv() => {
                if let Ok(event) = ev
                    && (event.target.is_none() || event.target == session)
                {
                    write_text(&mut writer, &event.value).await;
                }
            }
            _ = ticker.tick() => {
                write_text(&mut writer, &json!({"MessageType": "KeepAlive"})).await;
            }
        }
    }

    #[cfg(feature = "syncplay")]
    if let Some(session) = session {
        super::syncplay::drop_session(&state, &session).await;
    }
}

async fn read_frame<R: tokio::io::AsyncRead + Unpin>(reader: &mut R) -> Option<(u8, Vec<u8>)> {
    use tokio::io::AsyncReadExt;
    let mut header = [0u8; 2];
    reader.read_exact(&mut header).await.ok()?;
    let opcode = header[0] & 0x0F;
    let masked = header[1] & 0x80 != 0;
    let mut len = (header[1] & 0x7F) as usize;
    if len == 126 {
        let mut ext = [0u8; 2];
        reader.read_exact(&mut ext).await.ok()?;
        len = u16::from_be_bytes(ext) as usize;
    } else if len == 127 {
        let mut ext = [0u8; 8];
        reader.read_exact(&mut ext).await.ok()?;
        len = u64::from_be_bytes(ext) as usize;
    }
    let mut mask = [0u8; 4];
    if masked {
        reader.read_exact(&mut mask).await.ok()?;
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload).await.ok()?;
    if masked {
        for i in 0..len {
            payload[i] ^= mask[i % 4];
        }
    }
    Some((opcode, payload))
}

async fn write_text<W: tokio::io::AsyncWrite + Unpin>(writer: &mut W, value: &serde_json::Value) {
    let bytes = serde_json::to_vec(value).unwrap_or_default();
    write_frame(writer, 0x1, &bytes).await;
}

async fn write_frame<W: tokio::io::AsyncWrite + Unpin>(writer: &mut W, opcode: u8, payload: &[u8]) {
    use tokio::io::AsyncWriteExt;
    let mut frame = Vec::with_capacity(10 + payload.len());
    frame.push(0x80 | opcode);
    if payload.len() < 126 {
        frame.push(payload.len() as u8);
    } else if payload.len() < 65536 {
        frame.push(126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        frame.push(127);
        frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    frame.extend_from_slice(payload);
    let _ = writer.write_all(&frame).await;
    let _ = writer.flush().await;
}

#[cfg(test)]
mod event_tests {
    use super::*;

    #[tokio::test]
    async fn external_event_bus_receives_session_updates() {
        let (tx, mut rx) = tokio::sync::broadcast::channel(8);
        let state = JellyfinState::with_events(None, tx);
        state.publish(serde_json::json!({"MessageType": "Sessions"}));
        state.publish_to(Some("other"), serde_json::json!({"MessageType": "Hidden"}));
        let event = rx.recv().await.expect("event received");
        assert_eq!(event.target, None);
        assert_eq!(event.value["MessageType"], "Sessions");
        let event = rx.recv().await.expect("targeted event received");
        assert_eq!(event.target.as_deref(), Some("other"));
    }
}
