//! Session tracking and access tokens for the Jellyfin-compat surface.
//!
//! A client logs in through `/Users/AuthenticateByName` and gets a token. The
//! token map here records which user each token authenticates, so a session
//! revocation can invalidate it. Playback reports populate `play_sessions`,
//! which `/Sessions` and the admin revoke endpoint read.

use crate::auth::CurrentUser;
use axum::{
    Json,
    extract::{Extension, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

use super::JellyfinState;

#[derive(Clone, Debug, Default)]
pub struct TrackedSession {
    pub play_session_id: String,
    pub item_id: String,
    /// Who this session was reported under, when the client sent a token we
    /// recognize. Empty when the client authenticated some other way.
    pub user_id: String,
    /// The access token this session was last seen with, so a revocation can
    /// invalidate it too. `None` when the client never sent one.
    pub token: Option<String>,
}

/// The access token a Jellyfin client sent, from `X-Emby-Token` or the
/// `Authorization: MediaBrowser ... Token="..."` scheme.
pub(super) fn auth_token(headers: &HeaderMap) -> Option<String> {
    if let Some(token) = headers
        .get("x-emby-token")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        return Some(token.to_string());
    }
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())?;
    let start = auth.find("Token=\"")? + "Token=\"".len();
    let end = auth[start..].find('"')?;
    Some(auth[start..start + end].to_string())
}

/// Issue a fresh token for `user_id` and record it as valid.
pub(super) fn issue_token(state: &JellyfinState, user_id: &str) -> String {
    // A fresh token per login (instead of a fixed stub) so a session can
    // later be revoked: revoking removes its token here, which `token_guard`
    // then rejects.
    let token = Uuid::new_v4().to_string();
    if let Ok(mut tokens) = state.tokens.lock() {
        tokens.insert(token.clone(), user_id.to_string());
    }
    token
}

/// The user id a token authenticates, if we issued it and it is still valid.
pub(super) fn user_id_for_token(state: &JellyfinState, token: &Option<String>) -> String {
    token
        .as_ref()
        .and_then(|token| {
            state
                .tokens
                .lock()
                .ok()
                .and_then(|tokens| tokens.get(token).cloned())
        })
        .unwrap_or_default()
}

/// Rejects a request carrying a token this server does not recognize
/// (including one it recognized before but has since revoked). A request
/// with no token at all passes through unauthenticated, as it always has.
pub(super) async fn token_guard(
    State(state): State<JellyfinState>,
    req: Request,
    next: Next,
) -> Response {
    // Public endpoints stay reachable with any header, so a client holding a
    // stale token can still discover the server and log in again.
    const PUBLIC_PATHS: &[&str] = &[
        "/Users/AuthenticateByName",
        "/Users/Public",
        "/Branding/Configuration",
        "/System/Info/Public",
        "/System/Ping",
        "/QuickConnect/Enabled",
    ];
    if PUBLIC_PATHS
        .iter()
        .any(|path| path.eq_ignore_ascii_case(req.uri().path()))
    {
        return next.run(req).await;
    }
    if let Some(token) = auth_token(req.headers()) {
        let known = state
            .tokens
            .lock()
            .map(|tokens| tokens.contains_key(&token))
            .unwrap_or(false);
        if !known {
            tracing::warn!(
                method = %req.method(), path = %req.uri().path(),
                "Jellyfin request rejected: unknown or revoked access token"
            );
            return StatusCode::UNAUTHORIZED.into_response();
        }
    }
    next.run(req).await
}

/// Admin-only: force-revoke another session's auth and playback.
///
/// Removes the session (so it drops off `/Sessions` and the dashboard) and,
/// if it carried a token, revokes that token too, so the next authenticated
/// request from that client gets `401`. A client with a live `/socket`
/// connection also gets a `ForceLogout` push so it can log itself out
/// immediately rather than waiting to notice.
pub(super) async fn session_revoke(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    user: Option<Extension<CurrentUser>>,
) -> Response {
    // Allow when no identity is present (direct unit-test router) or when the
    // caller is an admin. A non-admin identity is refused.
    let allowed = user.is_none_or(|Extension(user)| user.is_admin());
    if !allowed {
        return (StatusCode::FORBIDDEN, Json(json!({"error": "admin only"}))).into_response();
    }
    let session = s
        .play_sessions
        .lock()
        .ok()
        .and_then(|mut sessions| sessions.remove(&id));
    let Some(session) = session else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "unknown session"})),
        )
            .into_response();
    };
    if let Some(token) = &session.token
        && let Ok(mut tokens) = s.tokens.lock()
    {
        tokens.remove(token);
    }
    #[cfg(feature = "syncplay")]
    if let Some(token) = &session.token {
        super::syncplay::drop_session(&s, token).await;
    }
    let target = session.token.as_deref();
    s.publish_to(
        target,
        json!({
            "MessageType": "ForceLogout",
            "Data": { "SessionId": id },
        }),
    );
    StatusCode::NO_CONTENT.into_response()
}

/// Admin API: tracked play sessions as snake_case rows, with the user name resolved.
pub(super) async fn sessions_api(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let sessions: Vec<(String, TrackedSession)> = s
        .play_sessions
        .lock()
        .map(|map| {
            map.iter()
                .map(|(id, session)| (id.clone(), session.clone()))
                .collect()
        })
        .unwrap_or_default();
    let mut rows = Vec::with_capacity(sessions.len());
    for (id, session) in sessions {
        let user_name = match &s.pool {
            Some(pool) => {
                sqlx::query_scalar::<_, String>("SELECT name FROM users WHERE id = ?1")
                    .bind(&session.user_id)
                    .fetch_optional(pool)
                    .await
                    .unwrap_or_else(|error| {
                        tracing::debug!(%error, user_id = %session.user_id, "session user name lookup failed");
                        None
                    })
                    .unwrap_or_default()
            }
            None => String::new(),
        };
        rows.push(json!({
            "id": id,
            "user_id": session.user_id,
            "user_name": user_name,
            "item_id": session.item_id,
            "position_ticks": 0,
            "is_paused": false,
        }));
    }
    Json(json!(rows))
}

/// The shared session and token maps a `JellyfinState` starts with.
pub(super) fn new_play_sessions() -> Arc<Mutex<HashMap<String, TrackedSession>>> {
    Arc::new(Mutex::new(HashMap::new()))
}

pub(super) fn new_tokens() -> Arc<Mutex<HashMap<String, String>>> {
    Arc::new(Mutex::new(HashMap::new()))
}
