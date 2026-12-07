//! Jellyfin-compatible SyncPlay: group watch, scoped to the minimal subset
//! that keeps sessions' playback position/pause/seek in sync.
//!
//! Real Jellyfin SyncPlay also covers shared playlists/queues
//! (`SetNewQueue`, `Queue`, `NextItem`, `PreviousItem`, `SetRepeatMode`,
//! `SetShuffleMode`), buffering negotiation (`Buffering`, `Ready`,
//! `SetIgnoreWait`) and latency ping-pong (`Ping`). None of that is
//! implemented here: see `docs/parity-progress.md` gap 10 for what is
//! covered and what is not.
//!
//! This adapter has no authenticated per-connection session (the rest of
//! `src/jellyfin` already works this way: `Sessions/Playing` etc. key off a
//! client-supplied `PlaySessionId` rather than a session derived from an
//! auth token). SyncPlay here follows the same pattern: callers identify
//! themselves with a `SessionId` of their choosing and pass it (plus, where
//! relevant, `GroupId`) on every call. `New`/`Join` return the group id in
//! the JSON body instead of only pushing it over `/socket`, since there is
//! no token-to-connection mapping to push it through.
//!
//! State lives in `sync_play_groups` / `sync_play_group_members`
//! (migrations/0066_sync_play.sql) so it survives across the group's life,
//! and position/pause/seek fan-out reuses the same `tokio::sync::broadcast`
//! bus the `/socket` endpoint already uses for session and library events
//! (see `JellyfinState::events`) rather than a second mechanism.
//!
//! Cleanup: a group with no remaining members is deleted immediately on
//! `Leave`. This is the simplest correct behavior available without a
//! presence/heartbeat mechanism; a session that disappears without calling
//! `Leave` (crash, network loss) leaves its membership row until another
//! caller leaves that group empties it, or forever if no one does. That
//! matches this adapter's existing session bookkeeping, which also has no
//! session expiry.

use super::JellyfinState;
use axum::{
    Json, Router, body::Bytes, extract::State, http::StatusCode, response::IntoResponse,
    routing::post,
};
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

pub fn router() -> Router<JellyfinState> {
    Router::new()
        .route("/SyncPlay/New", post(new_group))
        .route("/SyncPlay/Join", post(join_group))
        .route("/SyncPlay/Leave", post(leave_group))
        .route("/SyncPlay/Unpause", post(unpause))
        .route("/SyncPlay/Pause", post(pause))
        .route("/SyncPlay/Seek", post(seek))
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn parse<T: Default + for<'de> Deserialize<'de>>(body: &Bytes) -> T {
    if body.is_empty() {
        T::default()
    } else {
        serde_json::from_slice(body).unwrap_or_default()
    }
}

#[derive(Deserialize, Default)]
struct NewGroupRequest {
    #[serde(rename = "GroupName", default)]
    group_name: Option<String>,
    #[serde(rename = "SessionId", default)]
    session_id: Option<String>,
}

#[derive(Deserialize, Default)]
struct JoinGroupRequest {
    #[serde(rename = "GroupId", default)]
    group_id: Option<String>,
    #[serde(rename = "SessionId", default)]
    session_id: Option<String>,
}

#[derive(Deserialize, Default)]
struct LeaveGroupRequest {
    #[serde(rename = "GroupId", default)]
    group_id: Option<String>,
    #[serde(rename = "SessionId", default)]
    session_id: Option<String>,
}

#[derive(Deserialize, Default)]
struct PlaybackCommandRequest {
    #[serde(rename = "GroupId", default)]
    group_id: Option<String>,
    #[serde(rename = "PositionTicks", default)]
    position_ticks: Option<i64>,
}

/// Broadcast a SyncPlay group-membership change. Mirrors Jellyfin's
/// `GroupUpdate` WebSocket message type (`Data.Type` of `GroupJoined`,
/// `UserJoined`, `UserLeft`).
fn publish_group_update(state: &JellyfinState, kind: &str, group_id: &str, session_id: &str) {
    state.publish(json!({
        "MessageType": "GroupUpdate",
        "Data": { "Type": kind, "GroupId": group_id, "SessionId": session_id }
    }));
}

/// Broadcast a SyncPlay playback command. Mirrors Jellyfin's
/// `SyncPlayCommand` WebSocket message type.
fn publish_command(state: &JellyfinState, command: &str, group_id: &str, position_ticks: i64) {
    state.publish(json!({
        "MessageType": "SyncPlayCommand",
        "Data": {
            "Command": command,
            "GroupId": group_id,
            "PositionTicks": position_ticks,
            "When": now(),
        }
    }));
}

async fn new_group(
    State(s): State<JellyfinState>,
    body: Bytes,
) -> impl axum::response::IntoResponse {
    let Some(pool) = &s.pool else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let req: NewGroupRequest = parse(&body);
    let group_id = Uuid::new_v4().to_string();
    let session_id = req.session_id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let name = req
        .group_name
        .unwrap_or_else(|| "SyncPlay Group".to_string());
    let ts = now();

    if sqlx::query(
        "INSERT INTO sync_play_groups (id, name, item_id, position_ticks, is_paused, updated_at) \
         VALUES (?, ?, NULL, 0, 1, ?)",
    )
    .bind(&group_id)
    .bind(&name)
    .bind(&ts)
    .execute(pool)
    .await
    .is_err()
    {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let _ = sqlx::query(
        "INSERT OR IGNORE INTO sync_play_group_members (group_id, session_id) VALUES (?, ?)",
    )
    .bind(&group_id)
    .bind(&session_id)
    .execute(pool)
    .await;

    publish_group_update(&s, "GroupJoined", &group_id, &session_id);
    Json(json!({ "GroupId": group_id, "SessionId": session_id })).into_response()
}

async fn join_group(
    State(s): State<JellyfinState>,
    body: Bytes,
) -> impl axum::response::IntoResponse {
    let Some(pool) = &s.pool else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let req: JoinGroupRequest = parse(&body);
    let Some(group_id) = req.group_id else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let exists = sqlx::query("SELECT 1 FROM sync_play_groups WHERE id = ?")
        .bind(&group_id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .is_some();
    if !exists {
        return StatusCode::NOT_FOUND.into_response();
    }
    let session_id = req.session_id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let _ = sqlx::query(
        "INSERT OR IGNORE INTO sync_play_group_members (group_id, session_id) VALUES (?, ?)",
    )
    .bind(&group_id)
    .bind(&session_id)
    .execute(pool)
    .await;

    publish_group_update(&s, "UserJoined", &group_id, &session_id);
    Json(json!({ "GroupId": group_id, "SessionId": session_id })).into_response()
}

async fn leave_group(State(s): State<JellyfinState>, body: Bytes) -> StatusCode {
    let Some(pool) = &s.pool else {
        return StatusCode::SERVICE_UNAVAILABLE;
    };
    let req: LeaveGroupRequest = parse(&body);
    let (Some(group_id), Some(session_id)) = (req.group_id, req.session_id) else {
        return StatusCode::BAD_REQUEST;
    };

    let _ =
        sqlx::query("DELETE FROM sync_play_group_members WHERE group_id = ? AND session_id = ?")
            .bind(&group_id)
            .bind(&session_id)
            .execute(pool)
            .await;

    publish_group_update(&s, "UserLeft", &group_id, &session_id);

    let remaining: i64 =
        sqlx::query("SELECT COUNT(*) AS n FROM sync_play_group_members WHERE group_id = ?")
            .bind(&group_id)
            .fetch_one(pool)
            .await
            .map(|row| row.get::<i64, _>("n"))
            .unwrap_or(0);
    if remaining == 0 {
        // No members left: delete the group now rather than leaking an empty
        // row forever. See the module doc comment for the crash/disconnect
        // case this does not cover.
        let _ = sqlx::query("DELETE FROM sync_play_groups WHERE id = ?")
            .bind(&group_id)
            .execute(pool)
            .await;
    }
    StatusCode::NO_CONTENT
}

async fn apply_playback_command(
    s: &JellyfinState,
    body: Bytes,
    command: &str,
    force_paused: Option<bool>,
) -> StatusCode {
    let Some(pool) = &s.pool else {
        return StatusCode::SERVICE_UNAVAILABLE;
    };
    let req: PlaybackCommandRequest = parse(&body);
    let Some(group_id) = req.group_id else {
        return StatusCode::BAD_REQUEST;
    };
    let ts = now();
    let position_ticks = req.position_ticks.unwrap_or(0);

    let update_result = if let Some(paused) = force_paused {
        sqlx::query(
            "UPDATE sync_play_groups SET is_paused = ?, position_ticks = ?, updated_at = ? WHERE id = ?",
        )
        .bind(paused as i64)
        .bind(position_ticks)
        .bind(&ts)
        .bind(&group_id)
        .execute(pool)
        .await
    } else {
        sqlx::query("UPDATE sync_play_groups SET position_ticks = ?, updated_at = ? WHERE id = ?")
            .bind(position_ticks)
            .bind(&ts)
            .bind(&group_id)
            .execute(pool)
            .await
    };
    match update_result {
        Ok(result) if result.rows_affected() == 0 => return StatusCode::NOT_FOUND,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR,
        Ok(_) => {}
    }

    publish_command(s, command, &group_id, position_ticks);
    StatusCode::NO_CONTENT
}

async fn unpause(State(s): State<JellyfinState>, body: Bytes) -> StatusCode {
    apply_playback_command(&s, body, "Unpause", Some(false)).await
}

async fn pause(State(s): State<JellyfinState>, body: Bytes) -> StatusCode {
    apply_playback_command(&s, body, "Pause", Some(true)).await
}

async fn seek(State(s): State<JellyfinState>, body: Bytes) -> StatusCode {
    apply_playback_command(&s, body, "Seek", None).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Database, Downloads, Roots};
    use axum::body::Body;
    use axum::http::Request;
    use tempfile::TempDir;
    use tower::ServiceExt;

    async fn test_pool() -> (TempDir, sqlx::SqlitePool) {
        let dir = TempDir::new().unwrap();
        let cfg = Config {
            bind: "127.0.0.1:0".into(),
            roots: Roots::default(),
            database: Database {
                path: dir.path().join("onerarrt.db"),
            },
            downloads: Downloads::default(),
            tmdb_api_key: None,
            access: None,
            url_base: String::new(),
            completed_downloads: None,
        };
        crate::db::migrate(&cfg).await.unwrap();
        let pool = crate::db::connect(&cfg).await.unwrap();
        (dir, pool)
    }

    fn post_json(uri: &str, body: serde_json::Value) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&body).unwrap()))
            .unwrap()
    }

    async fn json_body(res: axum::http::Response<Body>) -> serde_json::Value {
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    }

    #[tokio::test]
    async fn two_sessions_join_the_same_group() {
        let (_dir, pool) = test_pool().await;
        let app = crate::jellyfin::router_with_pool(pool.clone());

        let res = app
            .clone()
            .oneshot(post_json(
                "/SyncPlay/New",
                json!({"SessionId": "sess-a", "GroupName": "movie night"}),
            ))
            .await
            .unwrap();
        let created = json_body(res).await;
        let group_id = created["GroupId"].as_str().unwrap().to_string();

        let res = app
            .oneshot(post_json(
                "/SyncPlay/Join",
                json!({"GroupId": group_id, "SessionId": "sess-b"}),
            ))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let members: i64 =
            sqlx::query("SELECT COUNT(*) AS n FROM sync_play_group_members WHERE group_id = ?")
                .bind(&group_id)
                .fetch_one(&pool)
                .await
                .unwrap()
                .get("n");
        assert_eq!(members, 2);
    }

    #[tokio::test]
    async fn playback_command_is_observed_on_the_broadcast_bus() {
        let (_dir, pool) = test_pool().await;
        let (tx, mut rx) = tokio::sync::broadcast::channel(16);
        let state = JellyfinState::with_events(Some(pool), tx);
        let app = crate::jellyfin::router_with_state(state);

        let res = app
            .clone()
            .oneshot(post_json("/SyncPlay/New", json!({"SessionId": "sess-a"})))
            .await
            .unwrap();
        let created = json_body(res).await;
        let group_id = created["GroupId"].as_str().unwrap().to_string();
        // Drain the GroupJoined event from New.
        let _ = rx.recv().await.unwrap();

        let res = app
            .clone()
            .oneshot(post_json(
                "/SyncPlay/Join",
                json!({"GroupId": group_id, "SessionId": "sess-b"}),
            ))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        // Drain the UserJoined event from Join.
        let _ = rx.recv().await.unwrap();

        // sess-a pauses; sess-b's socket (represented here by `rx`, the same
        // bus /socket subscribes to) observes it.
        let res = app
            .oneshot(post_json(
                "/SyncPlay/Pause",
                json!({"GroupId": group_id, "SessionId": "sess-a", "PositionTicks": 12345}),
            ))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);

        let event = rx.recv().await.unwrap();
        assert_eq!(event["MessageType"], "SyncPlayCommand");
        assert_eq!(event["Data"]["Command"], "Pause");
        assert_eq!(event["Data"]["GroupId"], group_id);
        assert_eq!(event["Data"]["PositionTicks"], 12345);
    }

    #[tokio::test]
    async fn leaving_removes_a_member_and_an_empty_group_is_cleaned_up() {
        let (_dir, pool) = test_pool().await;
        let app = crate::jellyfin::router_with_pool(pool.clone());

        let res = app
            .clone()
            .oneshot(post_json("/SyncPlay/New", json!({"SessionId": "sess-a"})))
            .await
            .unwrap();
        let created = json_body(res).await;
        let group_id = created["GroupId"].as_str().unwrap().to_string();

        let res = app
            .oneshot(post_json(
                "/SyncPlay/Leave",
                json!({"GroupId": group_id, "SessionId": "sess-a"}),
            ))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);

        let remaining: i64 =
            sqlx::query("SELECT COUNT(*) AS n FROM sync_play_group_members WHERE group_id = ?")
                .bind(&group_id)
                .fetch_one(&pool)
                .await
                .unwrap()
                .get("n");
        assert_eq!(remaining, 0);

        let group_still_exists: i64 =
            sqlx::query("SELECT COUNT(*) AS n FROM sync_play_groups WHERE id = ?")
                .bind(&group_id)
                .fetch_one(&pool)
                .await
                .unwrap()
                .get("n");
        assert_eq!(group_still_exists, 0, "empty group should be cleaned up");
    }
}
