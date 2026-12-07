//! People playing right now, with the option to stop a stream.

use super::group;
use crate::{State, components};
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

/// `/api/v1/sessions`: the tracked playback sessions.
pub fn load(_state: &State) {
    crate::client::spawn_get("sessions", |s, body| {
        crate::responses::apply_sessions(s, &body)
    });
}

fn session_row(kit: &Kit, session: &crate::SessionRow) -> El {
    let user = if session.user_name.trim().is_empty() {
        session.user_id.clone()
    } else {
        session.user_name.clone()
    };
    let id = session.id.clone();
    let revoke = Button::new("Revoke")
        .variant(ButtonVariant::Outline)
        .on_press(move |_s: &mut State| {
            let id = id.clone();
            crate::client::spawn_delete(&format!("sessions/{id}"), None, |s, resp| {
                let error = serde_json::from_str::<serde_json::Value>(&resp)
                    .ok()
                    .and_then(|v| v.get("error").and_then(|e| e.as_str().map(str::to_string)));
                if let Some(err) = error {
                    s.status = err;
                } else if resp.trim().is_empty() || resp.contains("\"ok\"") {
                    s.status = "Session revoked.".to_string();
                } else {
                    s.status = format!("Could not revoke: {resp}");
                }
                load(s);
            });
        })
        .build(kit);
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            text(user)
                .grow(1.0)
                .min_w(0.0)
                .font(kit.ty.body)
                .color(kit.c.text_base)
                .truncate(),
        )
        .child(
            text(session.item_id.clone())
                .font(kit.ty.mono)
                .color(kit.c.text_muted)
                .truncate(),
        )
        .child(revoke)
}

pub fn view(state: &State, kit: &Kit) -> El {
    let mut list = col().w_full().gap(4.0);
    if state.sessions.is_empty() {
        list = list.child(components::empty_state(
            kit,
            "No active sessions",
            "Sessions appear here while people watch something.",
        ));
    } else {
        for session in &state.sessions {
            list = list.child(session_row(kit, session));
        }
    }

    group(
        kit,
        "Sessions",
        "Revoking logs the Jellyfin client out and its token stops working.",
    )
    .child(list)
}
