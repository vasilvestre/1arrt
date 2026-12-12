//! Jellyfin-compatible SyncPlay: shared playback over Jellyfin's SyncPlay
//! HTTP and WebSocket protocol.
//!
//! Covered: group create/join/leave/list/get, the shared play queue
//! (`SetNewQueue`, `Queue`, `NextItem`, `PreviousItem`, `SetPlaylistItem`,
//! `RemoveFromPlaylist`, `MovePlaylistItem`), `Pause`/`Unpause`/`Seek`/`Stop`,
//! repeat and shuffle modes, and the outbound `SyncPlayGroupUpdate` /
//! `SyncPlayCommand` messages a Jellyfin client listens for.
//!
//! Behaviour a Jellyfin client depends on:
//!
//! - Group-wait negotiation. Members report `Buffering` and `Ready`; the group
//!   enters Jellyfin's `Waiting` state while a member buffers, then resumes, or
//!   gives up after 30 seconds. `SetIgnoreWait` keeps a member out of the wait.
//! - Latency compensation. `Ping` records the latency each client measures, so
//!   `SyncPlayCommand.When` sits ahead of `EmittedAt` by the highest ping in the
//!   group. Clients schedule playback against that offset.
//! - Per-session routing. Each update goes to the sockets of one group or one
//!   session (`JellyfinState::publish_to`), so a group never sees another.
//!
//! Session identity: Jellyfin derives the session from the auth token
//! (`RequestHelpers.GetSession`). This adapter issues tokens in
//! `sessions::issue_token`, so a token is used as the session id. Clients
//! that do not authenticate may name themselves with a `SessionId` in the
//! request body, which is what the tests and the pre-token adapter callers do.
//! A `/socket` client claims its session with `?api_key=<token>` or by sending
//! the token as a header; a socket without one only receives untargeted
//! broadcasts.
//!
//! Presence: a member leaves its group when its socket closes, when its token is
//! revoked, or when it stays silent for `PRESENCE_TTL` (a crash or a network
//! loss therefore clears within that delay instead of never).

use super::JellyfinState;
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Row, SqlitePool};
use uuid::Uuid;

/// How long a member may go without a SyncPlay request before it is treated
/// as gone. Jellyfin uses no timeout because it observes session end; a
/// timeout is the closest equivalent here. Jellyfin Web reports a `Ping` on
/// its time-sync cadence (every 10 minutes by default), so 15 minutes keeps a
/// live client in the group and forgets a dead one within a quarter hour.
const PRESENCE_TTL: i64 = 900;

/// Jellyfin's `Group.DefaultGroupWaitTimeout`.
const GROUP_WAIT_MS: i64 = 30_000;

/// Jellyfin's `Group.MaxPing`.
const MAX_PING_MS: i64 = 10_000;

const EMPTY_GUID: &str = "00000000-0000-0000-0000-000000000000";

pub fn router() -> Router<JellyfinState> {
    Router::new()
        .route("/SyncPlay/New", post(new_group))
        .route("/SyncPlay/Join", post(join_group))
        .route("/SyncPlay/Leave", post(leave_group))
        .route("/SyncPlay/List", get(list_groups))
        .route("/SyncPlay/Stop", post(stop))
        .route("/SyncPlay/Pause", post(pause))
        .route("/SyncPlay/Unpause", post(unpause))
        .route("/SyncPlay/Seek", post(seek))
        .route("/SyncPlay/Ping", post(ping))
        .route("/SyncPlay/Ready", post(ready))
        .route("/SyncPlay/Buffering", post(buffering))
        .route("/SyncPlay/SetIgnoreWait", post(set_ignore_wait))
        .route("/SyncPlay/SetNewQueue", post(set_new_queue))
        .route("/SyncPlay/Queue", post(queue_items))
        .route("/SyncPlay/NextItem", post(next_item))
        .route("/SyncPlay/PreviousItem", post(previous_item))
        .route("/SyncPlay/SetPlaylistItem", post(set_playlist_item))
        .route("/SyncPlay/RemoveFromPlaylist", post(remove_from_playlist))
        .route("/SyncPlay/MovePlaylistItem", post(move_playlist_item))
        .route("/SyncPlay/SetRepeatMode", post(set_repeat_mode))
        .route("/SyncPlay/SetShuffleMode", post(set_shuffle_mode))
        .route("/SyncPlay/{id}", get(get_group))
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// RFC 3339 for `now + ms`, the `When` a client plays at.
fn when_ms(ms: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::milliseconds(ms)).to_rfc3339()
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
struct CommandRequest {
    #[serde(rename = "GroupId", default)]
    group_id: Option<String>,
    #[serde(rename = "SessionId", default)]
    session_id: Option<String>,
    #[serde(rename = "PositionTicks", default)]
    position_ticks: Option<i64>,
    #[serde(rename = "PlaylistItemId", default)]
    playlist_item_id: Option<String>,
    #[serde(rename = "IsPlaying", default)]
    is_playing: Option<bool>,
    #[serde(rename = "IgnoreWait", default)]
    ignore_wait: Option<bool>,
    #[serde(rename = "Ping", default)]
    ping: Option<i64>,
}

#[derive(Deserialize, Default)]
struct PlayRequest {
    #[serde(rename = "GroupId", default)]
    group_id: Option<String>,
    #[serde(rename = "SessionId", default)]
    session_id: Option<String>,
    #[serde(rename = "PlayingQueue", default)]
    playing_queue: Vec<String>,
    #[serde(rename = "PlayingItemPosition", default)]
    playing_item_position: i64,
    #[serde(rename = "StartPositionTicks", default)]
    start_position_ticks: i64,
}

#[derive(Deserialize, Default)]
struct QueueRequest {
    #[serde(rename = "GroupId", default)]
    group_id: Option<String>,
    #[serde(rename = "SessionId", default)]
    session_id: Option<String>,
    #[serde(rename = "ItemIds", default)]
    item_ids: Vec<String>,
    #[serde(rename = "Mode", default)]
    mode: Option<String>,
}

#[derive(Deserialize, Default)]
struct RemoveFromPlaylistRequest {
    #[serde(rename = "GroupId", default)]
    group_id: Option<String>,
    #[serde(rename = "SessionId", default)]
    session_id: Option<String>,
    #[serde(rename = "PlaylistItemIds", default)]
    playlist_item_ids: Vec<String>,
    #[serde(rename = "ClearPlaylist", default)]
    clear_playlist: bool,
    #[serde(rename = "ClearPlayingItem", default)]
    clear_playing_item: bool,
}

#[derive(Deserialize, Default)]
struct MovePlaylistItemRequest {
    #[serde(rename = "GroupId", default)]
    group_id: Option<String>,
    #[serde(rename = "SessionId", default)]
    session_id: Option<String>,
    #[serde(rename = "PlaylistItemId", default)]
    playlist_item_id: Option<String>,
    #[serde(rename = "NewIndex", default)]
    new_index: i64,
}

#[derive(Deserialize, Default)]
struct ModeRequest {
    #[serde(rename = "GroupId", default)]
    group_id: Option<String>,
    #[serde(rename = "SessionId", default)]
    session_id: Option<String>,
    #[serde(rename = "Mode", default)]
    mode: Option<String>,
}

/// Who is asking. `session` is the token when the caller authenticated,
/// otherwise whatever `SessionId` the body carried.
struct Caller {
    session: String,
    name: String,
}

/// The shared state of one group, as stored in `sync_play_groups`.
struct Group {
    id: String,
    name: String,
    item_id: Option<String>,
    position_ticks: i64,
    is_paused: bool,
    playing_index: i64,
    repeat_mode: String,
    shuffle_mode: String,
    updated_at: String,
    /// Unix milliseconds at which a group wait gives up.
    wait_deadline: Option<i64>,
    /// An `Unpause` is held back by the current wait.
    pending_unpause: bool,
}

impl Group {
    /// Jellyfin's `GroupStateType`.
    fn state(&self) -> &'static str {
        if self.item_id.is_none() {
            "Idle"
        } else if self.waiting() {
            "Waiting"
        } else if self.is_paused {
            "Paused"
        } else {
            "Playing"
        }
    }

    fn waiting(&self) -> bool {
        self.item_id.is_some()
            && !self.is_paused
            && self
                .wait_deadline
                .is_some_and(|deadline| deadline > now_ms())
    }
}

/// A queue entry: playlist id first, item id second, in play order.
type QueueItem = (String, String);

fn empty_response(code: StatusCode) -> Response {
    code.into_response()
}

async fn user_name(pool: &SqlitePool, user_id: &str) -> Option<String> {
    sqlx::query("SELECT name FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .map(|row| row.get::<String, _>("name"))
}

async fn identify(s: &JellyfinState, headers: &HeaderMap, body_session: Option<&str>) -> Caller {
    let token = super::sessions::auth_token(headers);
    let user_id = super::sessions::user_id_for_token(s, &token);
    let name = match &s.pool {
        Some(pool) if !user_id.is_empty() => user_name(pool, &user_id)
            .await
            .unwrap_or_else(|| user_id.clone()),
        _ => body_session.unwrap_or("unknown").to_string(),
    };
    let session = token
        .or_else(|| body_session.map(str::to_string))
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    Caller { session, name }
}

/// Forget members that stopped calling, and the groups they leave empty.
async fn prune_stale(pool: &SqlitePool) {
    let cutoff = now_secs() - PRESENCE_TTL;
    let _ = sqlx::query("DELETE FROM sync_play_group_members WHERE last_seen < ?")
        .bind(cutoff)
        .execute(pool)
        .await;
    let _ = sqlx::query(
        "DELETE FROM sync_play_groups WHERE id NOT IN (SELECT group_id FROM sync_play_group_members)",
    )
    .execute(pool)
    .await;
}

async fn load_group(pool: &SqlitePool, id: &str) -> Option<Group> {
    let row = sqlx::query(
        "SELECT id, name, item_id, position_ticks, is_paused, playing_index, repeat_mode, \
         shuffle_mode, updated_at, wait_deadline, pending_unpause \
         FROM sync_play_groups WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()?;
    Some(Group {
        id: row.get("id"),
        name: row.get("name"),
        item_id: row.get("item_id"),
        position_ticks: row.get("position_ticks"),
        is_paused: row.get::<i64, _>("is_paused") != 0,
        playing_index: row.get("playing_index"),
        repeat_mode: row.get("repeat_mode"),
        shuffle_mode: row.get("shuffle_mode"),
        updated_at: row.get("updated_at"),
        wait_deadline: row.get("wait_deadline"),
        pending_unpause: row.get::<i64, _>("pending_unpause") != 0,
    })
}

async fn load_queue(pool: &SqlitePool, group_id: &str) -> Vec<QueueItem> {
    sqlx::query(
        "SELECT playlist_item_id, item_id FROM sync_play_queue_items WHERE group_id = ? \
         ORDER BY position",
    )
    .bind(group_id)
    .fetch_all(pool)
    .await
    .map(|rows| {
        rows.into_iter()
            .map(|row| (row.get("playlist_item_id"), row.get("item_id")))
            .collect()
    })
    .unwrap_or_default()
}

async fn participants(pool: &SqlitePool, group_id: &str) -> Vec<String> {
    sqlx::query("SELECT user_name FROM sync_play_group_members WHERE group_id = ? ORDER BY rowid")
        .bind(group_id)
        .fetch_all(pool)
        .await
        .map(|rows| rows.into_iter().map(|row| row.get("user_name")).collect())
        .unwrap_or_default()
}

async fn group_info(pool: &SqlitePool, group: &Group) -> Value {
    json!({
        "GroupId": group.id,
        "GroupName": group.name,
        "State": group.state(),
        "Participants": participants(pool, &group.id).await,
        "LastUpdatedAt": group.updated_at,
    })
}

async fn save(pool: &SqlitePool, group: &mut Group) -> Result<(), sqlx::Error> {
    group.updated_at = now();
    sqlx::query(
        "UPDATE sync_play_groups SET item_id = ?, position_ticks = ?, is_paused = ?, \
         playing_index = ?, repeat_mode = ?, shuffle_mode = ?, updated_at = ?, \
         wait_deadline = ?, pending_unpause = ? WHERE id = ?",
    )
    .bind(&group.item_id)
    .bind(group.position_ticks)
    .bind(group.is_paused as i64)
    .bind(group.playing_index)
    .bind(&group.repeat_mode)
    .bind(&group.shuffle_mode)
    .bind(&group.updated_at)
    .bind(group.wait_deadline)
    .bind(group.pending_unpause as i64)
    .bind(&group.id)
    .execute(pool)
    .await
    .map(|_| ())
}

/// Insert or refresh a membership row and its heartbeat.
async fn touch_member(pool: &SqlitePool, group_id: &str, caller: &Caller) {
    let _ = sqlx::query(
        "INSERT INTO sync_play_group_members (group_id, session_id, user_name, last_seen) \
         VALUES (?, ?, ?, ?) ON CONFLICT(group_id, session_id) DO UPDATE SET \
         user_name = excluded.user_name, last_seen = excluded.last_seen",
    )
    .bind(group_id)
    .bind(&caller.session)
    .bind(&caller.name)
    .bind(now_secs())
    .execute(pool)
    .await;
}

/// Refresh the heartbeat of an existing member. `false` when the session is
/// not in the group (Jellyfin drops such a request).
async fn refresh_member(pool: &SqlitePool, group_id: &str, session: &str) -> bool {
    sqlx::query(
        "UPDATE sync_play_group_members SET last_seen = ? WHERE group_id = ? AND session_id = ?",
    )
    .bind(now_secs())
    .bind(group_id)
    .bind(session)
    .execute(pool)
    .await
    .map(|result| result.rows_affected() == 1)
    .unwrap_or(false)
}

/// Send `value` to the sockets of every member of `group_id`, skipping `except`.
async fn send_group(s: &JellyfinState, group_id: &str, except: Option<&str>, value: &Value) {
    let Some(pool) = s.pool.as_ref() else {
        return;
    };
    let sessions: Vec<String> =
        sqlx::query_scalar("SELECT session_id FROM sync_play_group_members WHERE group_id = ?")
            .bind(group_id)
            .fetch_all(pool)
            .await
            .unwrap_or_default();
    for session in sessions {
        if Some(session.as_str()) != except {
            s.publish_to(Some(&session), value.clone());
        }
    }
}

fn update_payload(kind: &str, group_id: &str, data: Value) -> Value {
    json!({
        "MessageType": "SyncPlayGroupUpdate",
        "MessageId": Uuid::new_v4().to_string(),
        "Data": { "Type": kind, "GroupId": group_id, "Data": data }
    })
}

/// Send one update to a single session, whether or not it belongs to a group.
fn publish_to_session(s: &JellyfinState, session: &str, kind: &str, group_id: &str, data: Value) {
    s.publish_to(Some(session), update_payload(kind, group_id, data));
}

/// Feed a `SyncPlayGroupUpdate` to the sockets of one group.
async fn publish_update(s: &JellyfinState, kind: &str, group_id: &str, data: Value) {
    let value = update_payload(kind, group_id, data);
    send_group(s, group_id, None, &value).await;
}

async fn publish_state(s: &JellyfinState, group: &Group, reason: &str) {
    publish_update(
        s,
        "StateUpdate",
        &group.id,
        json!({ "State": group.state(), "Reason": reason }),
    )
    .await;
}

/// Send a `SyncPlayCommand`. `When` sits ahead of `EmittedAt` by the highest
/// latency reported in the group: that offset is what a client uses to schedule
/// playback, so a slower member does not start early.
///
/// `playlist_item_id` is the queue entry the command applies to. Handlers
/// that do not load the queue (pause, seek) pass `EMPTY_GUID`: the client
/// already knows which item it is playing.
async fn publish_command(
    s: &JellyfinState,
    group: &Group,
    command: &str,
    position_ticks: i64,
    playlist_item_id: &str,
) {
    let latency = highest_ping(s, &group.id).await;
    let value = json!({
        "MessageType": "SyncPlayCommand",
        "MessageId": Uuid::new_v4().to_string(),
        "Data": {
            "GroupId": group.id,
            "PlaylistItemId": playlist_item_id,
            "When": when_ms(latency),
            "PositionTicks": position_ticks,
            "Command": command,
            "EmittedAt": now(),
        }
    });
    send_group(s, &group.id, None, &value).await;
}

async fn publish_queue(s: &JellyfinState, group: &Group, queue: &[QueueItem], reason: &str) {
    let playlist: Vec<Value> = queue
        .iter()
        .map(|(playlist_item_id, item_id)| {
            json!({ "ItemId": item_id, "PlaylistItemId": playlist_item_id })
        })
        .collect();
    publish_update(
        s,
        "PlayQueue",
        &group.id,
        json!({
            "Reason": reason,
            "LastUpdate": group.updated_at,
            "Playlist": playlist,
            "PlayingItemIndex": group.playing_index,
            "StartPositionTicks": group.position_ticks,
            "IsPlaying": !group.is_paused,
            "ShuffleMode": group.shuffle_mode,
            "RepeatMode": group.repeat_mode,
        }),
    )
    .await;
}

/// Highest latency a member of `group_id` reported, in milliseconds.
async fn highest_ping(s: &JellyfinState, group_id: &str) -> i64 {
    let Some(pool) = s.pool.as_ref() else {
        return 0;
    };
    sqlx::query_scalar::<_, i64>(
        "SELECT COALESCE(MAX(ping), 0) FROM sync_play_group_members WHERE group_id = ?",
    )
    .bind(group_id)
    .fetch_one(pool)
    .await
    .unwrap_or(0)
    .clamp(0, MAX_PING_MS)
}

/// Record whether a member is buffering. Returns its `ignore_wait` flag, or
/// `None` when the session is not in the group.
async fn set_buffering(
    pool: &SqlitePool,
    group_id: &str,
    session: &str,
    buffering: bool,
    playlist_item_id: Option<&str>,
) -> Option<bool> {
    let changed = sqlx::query(
        "UPDATE sync_play_group_members SET is_buffering = ?, \
         playlist_item_id = COALESCE(?, playlist_item_id), last_seen = ? \
         WHERE group_id = ? AND session_id = ?",
    )
    .bind(buffering as i64)
    .bind(playlist_item_id)
    .bind(now_secs())
    .bind(group_id)
    .bind(session)
    .execute(pool)
    .await
    .map(|result| result.rows_affected() == 1)
    .unwrap_or(false);
    if !changed {
        return None;
    }
    sqlx::query_scalar::<_, i64>(
        "SELECT ignore_wait FROM sync_play_group_members WHERE group_id = ? AND session_id = ?",
    )
    .bind(group_id)
    .bind(session)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
    .map(|flag| flag != 0)
}

/// Store the caller's `SetIgnoreWait` choice. `false` when not a member.
async fn set_ignore_wait_flag(
    pool: &SqlitePool,
    group_id: &str,
    session: &str,
    ignore: bool,
) -> bool {
    sqlx::query(
        "UPDATE sync_play_group_members SET ignore_wait = ?, last_seen = ? \
         WHERE group_id = ? AND session_id = ?",
    )
    .bind(ignore as i64)
    .bind(now_secs())
    .bind(group_id)
    .bind(session)
    .execute(pool)
    .await
    .map(|result| result.rows_affected() == 1)
    .unwrap_or(false)
}

async fn clear_buffering(pool: &SqlitePool, group_id: &str) {
    let _ = sqlx::query("UPDATE sync_play_group_members SET is_buffering = 0 WHERE group_id = ?")
        .bind(group_id)
        .execute(pool)
        .await;
}

/// A member still holds the group back.
async fn blocking(pool: &SqlitePool, group_id: &str) -> bool {
    sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM sync_play_group_members \
         WHERE group_id = ? AND is_buffering = 1 AND ignore_wait = 0",
    )
    .bind(group_id)
    .fetch_one(pool)
    .await
    .unwrap_or(0)
        > 0
}

/// Hold an `Unpause` back once a member reports buffering. Returns whether the
/// group is now waiting; the caller saves and publishes.
async fn hold_for_buffering(pool: &SqlitePool, group: &mut Group) -> bool {
    if !blocking(pool, &group.id).await {
        group.wait_deadline = None;
        group.pending_unpause = false;
        return false;
    }
    group.wait_deadline = Some(now_ms() + GROUP_WAIT_MS);
    group.pending_unpause = true;
    true
}

/// End the wait once nobody buffers, or let it expire. Returns how it ended.
async fn settle(pool: &SqlitePool, group: &mut Group) -> Option<&'static str> {
    let deadline = group.wait_deadline?;
    let expired = deadline <= now_ms();
    if !expired && blocking(pool, &group.id).await {
        return None;
    }
    if expired {
        clear_buffering(pool, &group.id).await;
    }
    group.wait_deadline = None;
    if save(pool, group).await.is_err() {
        return None;
    }
    Some(if expired { "WaitTimeout" } else { "Ready" })
}

/// Queue id of the entry at `playing_index`.
async fn playing_playlist_item_id(pool: &SqlitePool, group: &Group) -> String {
    sqlx::query_scalar::<_, String>(
        "SELECT playlist_item_id FROM sync_play_queue_items WHERE group_id = ? AND position = ?",
    )
    .bind(&group.id)
    .bind(group.playing_index)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
    .unwrap_or_else(|| EMPTY_GUID.to_string())
}

/// Publish the state a wait ends in, and release the `Unpause` it held back.
async fn resume(s: &JellyfinState, pool: &SqlitePool, group: &mut Group, reason: &str) {
    let held = group.pending_unpause;
    group.pending_unpause = false;
    let _ = save(pool, group).await;
    publish_state(s, group, reason).await;
    if held && !group.is_paused {
        let playlist_item_id = playing_playlist_item_id(pool, group).await;
        publish_command(s, group, "Unpause", group.position_ticks, &playlist_item_id).await;
    }
}

/// Jellyfin sends `LibraryAccessDenied` when a queued item is not in the user's
/// library. This adapter has no per-user folder policy, so the check is that the
/// item exists.
async fn accessible(pool: &SqlitePool, item_id: &str) -> bool {
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM media_items WHERE id = ?")
        .bind(item_id)
        .fetch_one(pool)
        .await
        .unwrap_or(0)
        > 0
}

/// Resolve the caller, the group they address and their membership.
async fn target(
    s: &JellyfinState,
    headers: &HeaderMap,
    body_group_id: Option<&str>,
    body_session: Option<&str>,
) -> Result<(Caller, Group), StatusCode> {
    let pool = s.pool.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    prune_stale(pool).await;
    let caller = identify(s, headers, body_session).await;
    let group_id = match body_group_id {
        Some(id) if !id.is_empty() => id.to_string(),
        _ => group_of(pool, &caller.session)
            .await
            .ok_or(StatusCode::NOT_FOUND)?,
    };
    let mut group = load_group(pool, &group_id)
        .await
        .ok_or(StatusCode::NOT_FOUND)?;
    if !refresh_member(pool, &group_id, &caller.session).await {
        return Err(StatusCode::FORBIDDEN);
    }
    // Any request also settles a wait that ended or expired meanwhile.
    if let Some(reason) = settle(pool, &mut group).await {
        resume(s, pool, &mut group, reason).await;
    }
    Ok((caller, group))
}

async fn group_of(pool: &SqlitePool, session: &str) -> Option<String> {
    sqlx::query("SELECT group_id FROM sync_play_group_members WHERE session_id = ? LIMIT 1")
        .bind(session)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .map(|row| row.get("group_id"))
}

/// Remove a session from whatever group it is in, broadcasting the departure.
async fn leave_current(s: &JellyfinState, pool: &SqlitePool, session: &str) {
    let Some(group_id) = group_of(pool, session).await else {
        return;
    };
    let name: String =
        sqlx::query("SELECT user_name FROM sync_play_group_members WHERE session_id = ?")
            .bind(session)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten()
            .map(|row| row.get("user_name"))
            .unwrap_or_default();
    let _ =
        sqlx::query("DELETE FROM sync_play_group_members WHERE group_id = ? AND session_id = ?")
            .bind(&group_id)
            .bind(session)
            .execute(pool)
            .await;
    publish_update(s, "UserLeft", &group_id, json!(name)).await;
    publish_to_session(s, session, "GroupLeft", &group_id, json!(group_id.clone()));
    remove_group_if_empty(pool, &group_id).await;
}

/// A session ended: leave its group now rather than at the presence sweep.
/// Called when its socket closes and when its token is revoked.
pub(crate) async fn drop_session(s: &JellyfinState, session: &str) {
    if let Some(pool) = s.pool.as_ref() {
        leave_current(s, pool, session).await;
    }
}

async fn remove_group_if_empty(pool: &SqlitePool, group_id: &str) {
    let remaining: i64 =
        sqlx::query("SELECT COUNT(*) AS n FROM sync_play_group_members WHERE group_id = ?")
            .bind(group_id)
            .fetch_one(pool)
            .await
            .map(|row| row.get("n"))
            .unwrap_or(0);
    if remaining == 0 {
        let _ = sqlx::query("DELETE FROM sync_play_groups WHERE id = ?")
            .bind(group_id)
            .execute(pool)
            .await;
    }
}

async fn new_group(State(s): State<JellyfinState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    prune_stale(&pool).await;
    let req: NewGroupRequest = parse(&body);
    let caller = identify(&s, &headers, req.session_id.as_deref()).await;

    // Jellyfin leaves the previous group before creating a new one.
    leave_current(&s, &pool, &caller.session).await;

    let group = Group {
        id: Uuid::new_v4().to_string(),
        name: req
            .group_name
            .unwrap_or_else(|| "SyncPlay Group".to_string()),
        item_id: None,
        position_ticks: 0,
        is_paused: true,
        playing_index: 0,
        repeat_mode: "RepeatNone".to_string(),
        shuffle_mode: "Sorted".to_string(),
        updated_at: now(),
        wait_deadline: None,
        pending_unpause: false,
    };
    if sqlx::query(
        "INSERT INTO sync_play_groups (id, name, item_id, position_ticks, is_paused, \
         playing_index, repeat_mode, shuffle_mode, updated_at) \
         VALUES (?, ?, NULL, 0, 1, 0, ?, ?, ?)",
    )
    .bind(&group.id)
    .bind(&group.name)
    .bind(&group.repeat_mode)
    .bind(&group.shuffle_mode)
    .bind(&group.updated_at)
    .execute(&pool)
    .await
    .is_err()
    {
        return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
    }
    touch_member(&pool, &group.id, &caller).await;

    let info = group_info(&pool, &group).await;
    publish_to_session(&s, &caller.session, "GroupJoined", &group.id, info.clone());
    Json(info).into_response()
}

async fn join_group(State(s): State<JellyfinState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    prune_stale(&pool).await;
    let req: JoinGroupRequest = parse(&body);
    let Some(group_id) = req.group_id else {
        return empty_response(StatusCode::BAD_REQUEST);
    };
    let caller = identify(&s, &headers, req.session_id.as_deref()).await;
    let Some(group) = load_group(&pool, &group_id).await else {
        publish_to_session(
            &s,
            &caller.session,
            "GroupDoesNotExist",
            &group_id,
            json!(""),
        );
        return empty_response(StatusCode::NOT_FOUND);
    };

    if group_of(&pool, &caller.session).await.as_deref() != Some(group_id.as_str()) {
        leave_current(&s, &pool, &caller.session).await;
    }
    touch_member(&pool, &group.id, &caller).await;

    publish_to_session(
        &s,
        &caller.session,
        "GroupJoined",
        &group.id,
        group_info(&pool, &group).await,
    );
    send_group(
        &s,
        &group.id,
        Some(&caller.session),
        &update_payload("UserJoined", &group.id, json!(caller.name)),
    )
    .await;
    empty_response(StatusCode::NO_CONTENT)
}

async fn leave_group(State(s): State<JellyfinState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: LeaveGroupRequest = parse(&body);
    let caller = identify(&s, &headers, req.session_id.as_deref()).await;
    // Jellyfin's Leave takes no body: the session is implicit.
    let group_id = match req.group_id.filter(|id| !id.is_empty()) {
        Some(id) => id,
        None => match group_of(&pool, &caller.session).await {
            Some(id) => id,
            None => {
                publish_to_session(&s, &caller.session, "NotInGroup", "", json!(""));
                return empty_response(StatusCode::NO_CONTENT);
            }
        },
    };

    let _ =
        sqlx::query("DELETE FROM sync_play_group_members WHERE group_id = ? AND session_id = ?")
            .bind(&group_id)
            .bind(&caller.session)
            .execute(&pool)
            .await;
    publish_update(&s, "UserLeft", &group_id, json!(caller.name)).await;
    publish_to_session(&s, &caller.session, "GroupLeft", &group_id, json!(group_id));
    remove_group_if_empty(&pool, &group_id).await;
    empty_response(StatusCode::NO_CONTENT)
}

async fn list_groups(State(s): State<JellyfinState>) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    prune_stale(&pool).await;
    let ids: Vec<String> = sqlx::query("SELECT id FROM sync_play_groups ORDER BY updated_at DESC")
        .fetch_all(&pool)
        .await
        .map(|rows| rows.into_iter().map(|row| row.get("id")).collect())
        .unwrap_or_default();
    let mut groups = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(group) = load_group(&pool, &id).await {
            groups.push(group_info(&pool, &group).await);
        }
    }
    Json(Value::Array(groups)).into_response()
}

async fn get_group(State(s): State<JellyfinState>, Path(id): Path<String>) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    prune_stale(&pool).await;
    match load_group(&pool, &id).await {
        Some(group) => Json(group_info(&pool, &group).await).into_response(),
        None => empty_response(StatusCode::NOT_FOUND),
    }
}

async fn set_paused(s: &JellyfinState, headers: HeaderMap, body: Bytes, paused: bool) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: CommandRequest = parse(&body);
    let (_, mut group) = match target(
        s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };
    group.is_paused = paused;
    if let Some(ticks) = req.position_ticks {
        group.position_ticks = ticks.max(0);
    }
    if paused {
        group.wait_deadline = None;
        group.pending_unpause = false;
    }
    let command = if paused { "Pause" } else { "Unpause" };
    let held = !paused && hold_for_buffering(&pool, &mut group).await;
    if save(&pool, &mut group).await.is_err() {
        return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
    }
    if held {
        publish_state(s, &group, "Buffer").await;
        return empty_response(StatusCode::NO_CONTENT);
    }
    publish_state(s, &group, command).await;
    publish_command(s, &group, command, group.position_ticks, EMPTY_GUID).await;
    empty_response(StatusCode::NO_CONTENT)
}

async fn pause(State(s): State<JellyfinState>, headers: HeaderMap, body: Bytes) -> Response {
    set_paused(&s, headers, body, true).await
}

async fn unpause(State(s): State<JellyfinState>, headers: HeaderMap, body: Bytes) -> Response {
    set_paused(&s, headers, body, false).await
}

async fn seek(State(s): State<JellyfinState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: CommandRequest = parse(&body);
    let (_, mut group) = match target(
        &s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };
    group.position_ticks = req.position_ticks.unwrap_or(0).max(0);
    if save(&pool, &mut group).await.is_err() {
        return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
    }
    publish_command(&s, &group, "Seek", group.position_ticks, EMPTY_GUID).await;
    empty_response(StatusCode::NO_CONTENT)
}

async fn stop(State(s): State<JellyfinState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: CommandRequest = parse(&body);
    let (_, mut group) = match target(
        &s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };
    let _ = sqlx::query("DELETE FROM sync_play_queue_items WHERE group_id = ?")
        .bind(&group.id)
        .execute(&pool)
        .await;
    group.item_id = None;
    group.playing_index = 0;
    group.position_ticks = 0;
    group.is_paused = true;
    group.wait_deadline = None;
    group.pending_unpause = false;
    if save(&pool, &mut group).await.is_err() {
        return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
    }
    publish_state(&s, &group, "Stop").await;
    publish_command(&s, &group, "Stop", 0, EMPTY_GUID).await;
    empty_response(StatusCode::NO_CONTENT)
}

/// A member finished buffering: clear its flag and resume the group as soon as
/// nobody holds it back.
async fn ready(State(s): State<JellyfinState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: CommandRequest = parse(&body);
    let (caller, mut group) = match target(
        &s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };
    if set_buffering(&pool, &group.id, &caller.session, false, None)
        .await
        .is_none()
    {
        return empty_response(StatusCode::FORBIDDEN);
    }
    if let Some(reason) = settle(&pool, &mut group).await {
        resume(&s, &pool, &mut group, reason).await;
    }
    empty_response(StatusCode::NO_CONTENT)
}

/// A member reports whether it is buffering. A buffering member that does not
/// ignore the group wait holds playback for up to `GROUP_WAIT_MS`.
async fn buffering(State(s): State<JellyfinState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: CommandRequest = parse(&body);
    let (caller, mut group) = match target(
        &s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };
    let is_buffering = req.is_playing.unwrap_or(true);
    let Some(ignore_wait) = set_buffering(
        &pool,
        &group.id,
        &caller.session,
        is_buffering,
        req.playlist_item_id.as_deref(),
    )
    .await
    else {
        return empty_response(StatusCode::FORBIDDEN);
    };
    if is_buffering && !ignore_wait && group.item_id.is_some() && !group.is_paused {
        group.wait_deadline = Some(now_ms() + GROUP_WAIT_MS);
        if save(&pool, &mut group).await.is_err() {
            return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
        }
        publish_state(&s, &group, "Buffer").await;
    } else if !is_buffering && let Some(reason) = settle(&pool, &mut group).await {
        resume(&s, &pool, &mut group, reason).await;
    }
    empty_response(StatusCode::NO_CONTENT)
}

/// `SetIgnoreWait`: the calling member stops holding the group back.
async fn set_ignore_wait(
    State(s): State<JellyfinState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: CommandRequest = parse(&body);
    let (caller, mut group) = match target(
        &s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };
    let ignore = req.ignore_wait.unwrap_or(false);
    if !set_ignore_wait_flag(&pool, &group.id, &caller.session, ignore).await {
        return empty_response(StatusCode::FORBIDDEN);
    }
    if let Some(reason) = settle(&pool, &mut group).await {
        resume(&s, &pool, &mut group, reason).await;
    }
    empty_response(StatusCode::NO_CONTENT)
}

/// `Ping` carries the latency the client measured. The group uses the highest
/// one to schedule `SyncPlayCommand.When`.
async fn ping(State(s): State<JellyfinState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: CommandRequest = parse(&body);
    let (caller, group) = match target(
        &s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };
    let latency = req.ping.unwrap_or(0).clamp(0, MAX_PING_MS);
    let _ = sqlx::query(
        "UPDATE sync_play_group_members SET ping = ? WHERE group_id = ? AND session_id = ?",
    )
    .bind(latency)
    .bind(&group.id)
    .bind(&caller.session)
    .execute(&pool)
    .await;
    empty_response(StatusCode::NO_CONTENT)
}

async fn set_new_queue(
    State(s): State<JellyfinState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: PlayRequest = parse(&body);
    let (caller, mut group) = match target(
        &s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };

    for item_id in &req.playing_queue {
        if !accessible(&pool, item_id).await {
            publish_to_session(
                &s,
                &caller.session,
                "LibraryAccessDenied",
                &group.id,
                json!(""),
            );
            return empty_response(StatusCode::FORBIDDEN);
        }
    }

    let _ = sqlx::query("DELETE FROM sync_play_queue_items WHERE group_id = ?")
        .bind(&group.id)
        .execute(&pool)
        .await;
    let mut queue = Vec::with_capacity(req.playing_queue.len());
    for (position, item_id) in req.playing_queue.iter().enumerate() {
        let playlist_item_id = Uuid::new_v4().to_string();
        if insert_queue_item(
            &pool,
            &group.id,
            &playlist_item_id,
            item_id,
            position as i64,
        )
        .await
        .is_err()
        {
            return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
        }
        queue.push((playlist_item_id, item_id.clone()));
    }

    group.playing_index = req
        .playing_item_position
        .clamp(0, queue.len().saturating_sub(1) as i64);
    group.item_id = queue
        .get(group.playing_index as usize)
        .map(|(_, item_id)| item_id.clone());
    group.position_ticks = req.start_position_ticks.max(0);
    group.is_paused = group.item_id.is_none();
    if group.item_id.is_none() {
        group.wait_deadline = None;
        group.pending_unpause = false;
    }
    if save(&pool, &mut group).await.is_err() {
        return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
    }
    publish_queue(&s, &group, &queue, "NewPlaylist").await;
    if group.item_id.is_some() {
        let held = hold_for_buffering(&pool, &mut group).await;
        if save(&pool, &mut group).await.is_err() {
            return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
        }
        if held {
            publish_state(&s, &group, "Buffer").await;
        } else {
            publish_state(&s, &group, "Play").await;
            let playlist_item_id = queue
                .get(group.playing_index as usize)
                .map(|(id, _)| id.as_str())
                .unwrap_or(EMPTY_GUID);
            publish_command(
                &s,
                &group,
                "Unpause",
                group.position_ticks,
                playlist_item_id,
            )
            .await;
        }
    }
    empty_response(StatusCode::NO_CONTENT)
}

async fn insert_queue_item(
    pool: &SqlitePool,
    group_id: &str,
    playlist_item_id: &str,
    item_id: &str,
    position: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO sync_play_queue_items (playlist_item_id, group_id, item_id, position) \
         VALUES (?, ?, ?, ?)",
    )
    .bind(playlist_item_id)
    .bind(group_id)
    .bind(item_id)
    .bind(position)
    .execute(pool)
    .await
    .map(|_| ())
}

/// Rewrite queue positions so they match the given play order.
async fn reorder_queue(pool: &SqlitePool, queue: &[QueueItem]) {
    for (position, (playlist_item_id, _)) in queue.iter().enumerate() {
        let _ =
            sqlx::query("UPDATE sync_play_queue_items SET position = ? WHERE playlist_item_id = ?")
                .bind(position as i64)
                .bind(playlist_item_id)
                .execute(pool)
                .await;
    }
}

async fn queue_items(State(s): State<JellyfinState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: QueueRequest = parse(&body);
    let (caller, mut group) = match target(
        &s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };

    for item_id in &req.item_ids {
        if !accessible(&pool, item_id).await {
            publish_to_session(
                &s,
                &caller.session,
                "LibraryAccessDenied",
                &group.id,
                json!(""),
            );
            return empty_response(StatusCode::FORBIDDEN);
        }
    }

    let mut queue = load_queue(&pool, &group.id).await;
    let queue_next = req.mode.as_deref() == Some("QueueNext");
    let insert_at = if queue_next {
        (group.playing_index + 1).clamp(0, queue.len() as i64)
    } else {
        queue.len() as i64
    };
    for item_id in &req.item_ids {
        queue.insert(
            insert_at as usize,
            (Uuid::new_v4().to_string(), item_id.clone()),
        );
    }
    let _ = sqlx::query("DELETE FROM sync_play_queue_items WHERE group_id = ?")
        .bind(&group.id)
        .execute(&pool)
        .await;
    for (position, (playlist_item_id, item_id)) in queue.iter().enumerate() {
        let _ =
            insert_queue_item(&pool, &group.id, playlist_item_id, item_id, position as i64).await;
    }

    let was_empty = group.item_id.is_none();
    if was_empty && !queue.is_empty() {
        group.playing_index = 0;
        group.item_id = Some(queue[0].1.clone());
        group.position_ticks = 0;
        group.is_paused = false;
    }
    if save(&pool, &mut group).await.is_err() {
        return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
    }
    publish_queue(
        &s,
        &group,
        &queue,
        if queue_next { "QueueNext" } else { "Queue" },
    )
    .await;
    if was_empty && group.item_id.is_some() {
        let held = hold_for_buffering(&pool, &mut group).await;
        if save(&pool, &mut group).await.is_err() {
            return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
        }
        if held {
            publish_state(&s, &group, "Buffer").await;
        } else {
            publish_state(&s, &group, "Queue").await;
            publish_command(&s, &group, "Unpause", 0, &queue[0].0).await;
        }
    }
    empty_response(StatusCode::NO_CONTENT)
}

/// Move the playing index by one, honouring repeat mode at the edges.
async fn step(s: &JellyfinState, body: Bytes, headers: HeaderMap, forward: bool) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: CommandRequest = parse(&body);
    let (_, mut group) = match target(
        s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };
    let queue = load_queue(&pool, &group.id).await;
    if queue.is_empty() {
        return empty_response(StatusCode::NO_CONTENT);
    }

    let last = queue.len() as i64 - 1;
    let next = if forward {
        group.playing_index + 1
    } else {
        group.playing_index - 1
    };
    group.playing_index = if next > last {
        if group.repeat_mode == "RepeatAll" {
            0
        } else {
            last
        }
    } else if next < 0 {
        if group.repeat_mode == "RepeatAll" {
            last
        } else {
            0
        }
    } else {
        next
    };
    group.item_id = queue
        .get(group.playing_index as usize)
        .map(|(_, item_id)| item_id.clone());
    group.position_ticks = 0;
    group.is_paused = false;
    let held = hold_for_buffering(&pool, &mut group).await;
    if save(&pool, &mut group).await.is_err() {
        return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
    }
    publish_queue(
        s,
        &group,
        &queue,
        if forward { "NextItem" } else { "PreviousItem" },
    )
    .await;
    if held {
        publish_state(s, &group, "Buffer").await;
        return empty_response(StatusCode::NO_CONTENT);
    }
    let playlist_item_id = queue
        .get(group.playing_index as usize)
        .map(|(id, _)| id.as_str())
        .unwrap_or(EMPTY_GUID);
    publish_command(s, &group, "Unpause", 0, playlist_item_id).await;
    empty_response(StatusCode::NO_CONTENT)
}

async fn next_item(State(s): State<JellyfinState>, headers: HeaderMap, body: Bytes) -> Response {
    step(&s, body, headers, true).await
}

async fn previous_item(
    State(s): State<JellyfinState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    step(&s, body, headers, false).await
}

async fn set_playlist_item(
    State(s): State<JellyfinState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: CommandRequest = parse(&body);
    let (_, mut group) = match target(
        &s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };
    let queue = load_queue(&pool, &group.id).await;
    let Some(playlist_item_id) = req.playlist_item_id else {
        return empty_response(StatusCode::BAD_REQUEST);
    };
    let Some(index) = queue.iter().position(|(id, _)| id == &playlist_item_id) else {
        return empty_response(StatusCode::NOT_FOUND);
    };
    group.playing_index = index as i64;
    group.item_id = Some(queue[index].1.clone());
    group.position_ticks = 0;
    group.is_paused = false;
    let held = hold_for_buffering(&pool, &mut group).await;
    if save(&pool, &mut group).await.is_err() {
        return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
    }
    publish_queue(&s, &group, &queue, "SetCurrentItem").await;
    if held {
        publish_state(&s, &group, "Buffer").await;
    } else {
        publish_command(&s, &group, "Unpause", 0, &queue[index].0).await;
    }
    empty_response(StatusCode::NO_CONTENT)
}

async fn remove_from_playlist(
    State(s): State<JellyfinState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: RemoveFromPlaylistRequest = parse(&body);
    let (_, mut group) = match target(
        &s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };

    let mut queue = load_queue(&pool, &group.id).await;
    let playing = queue
        .get(group.playing_index as usize)
        .map(|(id, _)| id.clone());
    if req.clear_playlist {
        queue.clear();
    } else {
        queue.retain(|(id, _)| !req.playlist_item_ids.contains(id));
    }
    if req.clear_playing_item && playing.is_some() {
        queue.retain(|(id, _)| Some(id) != playing.as_ref());
    }
    let _ = sqlx::query("DELETE FROM sync_play_queue_items WHERE group_id = ?")
        .bind(&group.id)
        .execute(&pool)
        .await;
    for (position, (playlist_item_id, item_id)) in queue.iter().enumerate() {
        let _ =
            insert_queue_item(&pool, &group.id, playlist_item_id, item_id, position as i64).await;
    }
    group.playing_index = playing
        .as_ref()
        .and_then(|id| queue.iter().position(|(item, _)| item == id))
        .map(|index| index as i64)
        .unwrap_or_else(|| {
            group
                .playing_index
                .clamp(0, queue.len().saturating_sub(1) as i64)
        });
    group.item_id = queue
        .get(group.playing_index as usize)
        .map(|(_, item_id)| item_id.clone());
    if group.item_id.is_none() {
        group.is_paused = true;
        group.position_ticks = 0;
    }
    if save(&pool, &mut group).await.is_err() {
        return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
    }
    publish_queue(&s, &group, &queue, "RemoveItems").await;
    empty_response(StatusCode::NO_CONTENT)
}

async fn move_playlist_item(
    State(s): State<JellyfinState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: MovePlaylistItemRequest = parse(&body);
    let (_, mut group) = match target(
        &s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };
    let Some(playlist_item_id) = req.playlist_item_id else {
        return empty_response(StatusCode::BAD_REQUEST);
    };

    let mut queue = load_queue(&pool, &group.id).await;
    let playing_id = queue
        .get(group.playing_index as usize)
        .map(|(id, _)| id.clone());
    let Some(from) = queue.iter().position(|(id, _)| id == &playlist_item_id) else {
        return empty_response(StatusCode::NOT_FOUND);
    };
    let entry = queue.remove(from);
    let to = req.new_index.clamp(0, queue.len() as i64) as usize;
    queue.insert(to, entry);
    let _ = reorder_queue(&pool, &queue).await;
    // Keep the playing item playing: its index moved with it.
    group.playing_index = playing_id
        .and_then(|id| queue.iter().position(|(item, _)| item == &id))
        .unwrap_or(0) as i64;
    if save(&pool, &mut group).await.is_err() {
        return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
    }
    publish_queue(&s, &group, &queue, "MoveItem").await;
    empty_response(StatusCode::NO_CONTENT)
}

async fn set_mode(s: &JellyfinState, headers: HeaderMap, body: Bytes, repeat: bool) -> Response {
    let Some(pool) = s.pool.clone() else {
        return empty_response(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req: ModeRequest = parse(&body);
    let (_, mut group) = match target(
        s,
        &headers,
        req.group_id.as_deref(),
        req.session_id.as_deref(),
    )
    .await
    {
        Ok(value) => value,
        Err(code) => return empty_response(code),
    };
    if let Some(mode) = req.mode {
        if repeat {
            group.repeat_mode = mode;
        } else {
            group.shuffle_mode = mode;
        }
    }
    if save(&pool, &mut group).await.is_err() {
        return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
    }
    let queue = load_queue(&pool, &group.id).await;
    publish_queue(
        s,
        &group,
        &queue,
        if repeat { "RepeatMode" } else { "ShuffleMode" },
    )
    .await;
    empty_response(StatusCode::NO_CONTENT)
}

async fn set_repeat_mode(
    State(s): State<JellyfinState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    set_mode(&s, headers, body, true).await
}

async fn set_shuffle_mode(
    State(s): State<JellyfinState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    set_mode(&s, headers, body, false).await
}

#[cfg(test)]
mod tests;
