use crate::streaming::{self, DeviceProfile, Mode, TranscodeSession};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const SERVER_ID_KEY: &str = "onerarrt-server";

#[derive(Clone, Debug)]
pub struct TrackedSession {
    pub play_session_id: String,
    pub item_id: String,
}

#[derive(Clone)]
pub struct JellyfinState {
    pub pool: Option<SqlitePool>,
    pub registry: streaming::Registry,
    pub play_sessions: Arc<Mutex<HashMap<String, TrackedSession>>>,
}

impl JellyfinState {
    pub fn new(pool: Option<SqlitePool>) -> Self {
        Self {
            pool,
            registry: streaming::new_registry(),
            play_sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

pub fn router() -> Router {
    router_with_state(JellyfinState::new(None))
}

pub fn router_with_pool(pool: SqlitePool) -> Router {
    router_with_state(JellyfinState::new(Some(pool)))
}

pub fn router_with_state(state: JellyfinState) -> Router {
    Router::new()
        .route("/System/Info", get(system_info))
        .route("/System/Info/Public", get(system_info_public))
        .route("/Users/AuthenticateByName", post(auth_by_name))
        .route("/Users/Me", get(users_me))
        .route("/Users", get(users_list))
        .route("/Users/{id}", get(users_get))
        .route("/Items", get(items_list))
        .route("/Items/{id}", get(item_by_id))
        .route(
            "/Items/{id}/UserData",
            get(user_data_get).post(user_data_post),
        )
        .route("/Items/{id}/Images/{image_type}", get(item_image))
        .route(
            "/Items/{id}/Images/{image_type}/{index}",
            get(item_image_indexed),
        )
        .route(
            "/Items/{id}/PlaybackInfo",
            get(playback_info).post(playback_info),
        )
        .route("/Shows/{id}/Seasons", get(show_seasons))
        .route("/Shows/{id}/Episodes", get(show_episodes))
        .route("/Shows/NextUp", get(shows_next_up))
        .route("/Videos/{id}/stream", get(video_stream))
        .route("/Videos/{id}/master.m3u8", get(video_master))
        .route("/Videos/{id}/{segment}", get(video_segment))
        .route("/Audio/{id}/stream", get(audio_stream))
        .route("/Sessions", get(sessions_list))
        .route("/Sessions/Playing", post(session_playing))
        .route("/Sessions/Playing/Progress", post(session_progress))
        .route("/Sessions/Playing/Stopped", post(session_stopped))
        .route("/Sessions/Progress", post(session_progress))
        .route("/Sessions/Stopped", post(session_stopped))
        .route("/socket", get(ws_upgrade))
        .with_state(state)
}

fn server_id() -> String {
    Uuid::new_v5(&Uuid::NAMESPACE_URL, SERVER_ID_KEY.as_bytes()).to_string()
}

fn user_id(name: &str) -> String {
    Uuid::new_v5(&Uuid::NAMESPACE_URL, format!("user:{name}").as_bytes()).to_string()
}

fn play_session_id(item_id: &str) -> String {
    Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("playsession:{item_id}").as_bytes(),
    )
    .to_string()
}

async fn system_info(State(_s): State<JellyfinState>) -> Json<serde_json::Value> {
    Json(json!({
        "ServerName": "onerarrt",
        "Version": "0.1.0",
        "Id": server_id(),
    }))
}

async fn system_info_public(State(_s): State<JellyfinState>) -> Json<serde_json::Value> {
    Json(json!({
        "ServerName": "onerarrt",
        "Version": "0.1.0",
        "Id": server_id(),
        "StartupWizardCompleted": true,
    }))
}

#[derive(Deserialize)]
struct AuthReq {
    #[serde(rename = "Username")]
    username: String,
    #[serde(rename = "Pw")]
    _pw: Option<String>,
}

async fn auth_by_name(
    State(_s): State<JellyfinState>,
    _headers: HeaderMap,
    Json(req): Json<AuthReq>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let uid = user_id(&req.username);
    Ok(Json(json!({
        "User": { "Id": uid, "Name": req.username },
        "AccessToken": "dev-token",
        "ServerId": server_id(),
    })))
}

async fn users_me(State(_s): State<JellyfinState>) -> Json<serde_json::Value> {
    Json(json!({ "Id": user_id("admin"), "Name": "admin" }))
}

async fn users_list(State(_s): State<JellyfinState>) -> Json<serde_json::Value> {
    Json(json!([
        { "Id": user_id("admin"), "Name": "admin" }
    ]))
}

async fn users_get(
    State(_s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    Json(json!({ "Id": id, "Name": "admin" }))
}

// ---- DB helpers ----

#[derive(sqlx::FromRow, Clone)]
struct DbItem {
    id: String,
    kind: String,
    title: String,
    year: Option<i32>,
    path: String,
    size: i64,
    mtime: String,
}

async fn load_items(pool: &Option<SqlitePool>) -> Vec<DbItem> {
    let Some(pool) = pool else {
        return vec![];
    };
    sqlx::query_as::<_, DbItem>("SELECT id, kind, title, year, path, size, mtime FROM media_items")
        .fetch_all(pool)
        .await
        .unwrap_or_default()
}

fn jf_type(kind: &str) -> &'static str {
    match kind {
        "Series" => "Series",
        "Music" => "Audio",
        "Track" => "Audio",
        "Episode" => "Episode",
        "Anime" => "Movie",
        _ => "Movie",
    }
}

fn media_type(kind: &str) -> &'static str {
    if kind == "Music" || kind == "Track" {
        "Audio"
    } else {
        "Video"
    }
}

fn container_of(path: &str) -> String {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

fn media_source_id(item_id: &str) -> String {
    Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("mediasource:{item_id}").as_bytes(),
    )
    .to_string()
}

fn video_codec_of(path: &str) -> &'static str {
    match container_of(path).as_str() {
        "mkv" => "h264",
        "webm" => "vp9",
        _ => "h264",
    }
}

fn audio_codec_of(_path: &str) -> &'static str {
    "aac"
}

fn item_json(it: &DbItem) -> serde_json::Value {
    json!({
        "Id": it.id,
        "Name": it.title,
        "Type": jf_type(&it.kind),
        "MediaType": media_type(&it.kind),
        "RunTimeTicks": 0,
        "ProductionYear": it.year,
        "Path": it.path,
        "Size": it.size,
        "DateCreated": it.mtime,
        "CreatedDate": it.mtime,
        "ImageTags": {},
        "BackdropImageTags": [],
        "ParentId": null,
    })
}

#[derive(Deserialize, Default)]
struct ItemsQuery {
    #[serde(rename = "ParentId")]
    _parent_id: Option<String>,
    #[serde(rename = "Recursive")]
    _recursive: Option<String>,
    #[serde(rename = "IncludeItemTypes")]
    include_item_types: Option<String>,
    #[serde(rename = "Fields")]
    _fields: Option<String>,
    #[serde(rename = "SortBy")]
    sort_by: Option<String>,
    #[serde(rename = "SortOrder")]
    sort_order: Option<String>,
    #[serde(rename = "SearchTerm")]
    search_term: Option<String>,
    #[serde(rename = "StartIndex")]
    start_index: Option<usize>,
    #[serde(rename = "Limit")]
    limit: Option<usize>,
}

async fn items_list(
    State(s): State<JellyfinState>,
    Query(q): Query<ItemsQuery>,
) -> Json<serde_json::Value> {
    let mut items = load_items(&s.pool).await;
    // filter by include types
    if let Some(types) = &q.include_item_types {
        let wanted: Vec<String> = types.split(',').map(|x| x.trim().to_lowercase()).collect();
        items.retain(|it| wanted.contains(&jf_type(&it.kind).to_lowercase()));
    }
    if let Some(term) = &q.search_term {
        let t = term.to_lowercase();
        items.retain(|it| it.title.to_lowercase().contains(&t));
    }
    // sort
    let desc = q
        .sort_order
        .as_deref()
        .map(|x| x.eq_ignore_ascii_case("Descending"))
        .unwrap_or(false);
    match q.sort_by.as_deref() {
        Some(sb) if sb.eq_ignore_ascii_case("DateCreated") => {
            items.sort_by(|a, b| a.mtime.cmp(&b.mtime));
        }
        _ => {
            items.sort_by_key(|a| a.title.to_lowercase());
        }
    }
    if desc {
        items.reverse();
    }
    let total = items.len();
    let start = q.start_index.unwrap_or(0);
    let limit = q
        .limit
        .unwrap_or(total.saturating_sub(start).max(1).min(total));
    // if limit 0, treat as all
    let limit = if q.limit.is_none() { total } else { limit };
    let slice: Vec<_> = items.into_iter().skip(start).take(limit).collect();
    let arr: Vec<serde_json::Value> = slice.iter().map(item_json).collect();
    Json(json!({
        "Items": arr,
        "TotalRecordCount": total,
        "StartIndex": start,
    }))
}

async fn item_by_id(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let items = load_items(&s.pool).await;
    if let Some(it) = items.into_iter().find(|x| x.id == id) {
        Ok(Json(item_json(&it)))
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

async fn show_seasons(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    // No season grouping in catalog; return empty collection.
    let _ = (s, id);
    Json(json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }))
}

async fn show_episodes(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    _q: Query<std::collections::HashMap<String, String>>,
) -> Json<serde_json::Value> {
    let _ = (s, id);
    Json(json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }))
}

async fn shows_next_up(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let _ = s;
    Json(json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }))
}

async fn item_image(
    State(_s): State<JellyfinState>,
    Path((_id, _image_type)): Path<(String, String)>,
) -> Response {
    png_response()
}

async fn item_image_indexed(
    State(_s): State<JellyfinState>,
    Path((_id, _image_type, _index)): Path<(String, String, String)>,
) -> Response {
    png_response()
}

fn png_response() -> Response {
    // 1x1 transparent PNG
    let bytes: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    (
        StatusCode::OK,
        [("Content-Type", "image/png")],
        bytes.to_vec(),
    )
        .into_response()
}

fn find_item<'a>(items: &'a [DbItem], id: &str) -> Option<&'a DbItem> {
    items.iter().find(|x| x.id == id)
}

#[derive(Deserialize, Default)]
struct PlaybackInfoRequest {
    #[serde(rename = "DeviceProfile", default)]
    device_profile: Option<DeviceProfile>,
}

async fn playback_info(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let items = load_items(&s.pool).await;
    let it = find_item(&items, &id).ok_or(StatusCode::NOT_FOUND)?;

    let req: PlaybackInfoRequest = if body.is_empty() {
        PlaybackInfoRequest::default()
    } else {
        serde_json::from_slice(&body).unwrap_or_default()
    };

    let psid = play_session_id(&id);
    let source_id = media_source_id(&it.id);
    let container = container_of(&it.path);
    let video_codec = video_codec_of(&it.path);
    let audio_codec = audio_codec_of(&it.path);
    let mode = streaming::decide_with_profile(
        &container,
        video_codec,
        audio_codec,
        req.device_profile.as_ref(),
    );
    let direct = mode == Mode::Direct;

    let source = json!({
        "Id": source_id,
        "Name": it.title,
        "Path": it.path,
        "Protocol": "File",
        "SupportsDirectPlay": direct,
        "SupportsDirectStream": true,
        "SupportsTranscoding": true,
        "Container": container,
        "Size": it.size,
        "RunTimeTicks": 0,
        "Bitrate": 0,
        "MediaStreams": [
            { "Index": 0, "Type": "Video", "Codec": video_codec, "IsDefault": true },
            { "Index": 1, "Type": "Audio", "Codec": audio_codec, "IsDefault": true, "Language": "eng" }
        ],
        "DirectStreamUrl": format!(
            "/Videos/{}/stream?static=true&mediaSourceId={}",
            it.id, source_id
        ),
        "TranscodingUrl": format!(
            "/Videos/{}/master.m3u8?MediaSourceId={}&PlaySessionId={}",
            it.id, source_id, psid
        ),
        "TranscodingSubProtocol": "hls",
        "TranscodeReasons": if direct { json!([]) } else { json!(["ContainerNotSupported"]) },
    });
    Ok(Json(json!({
        "MediaSources": [source],
        "PlaySessionId": psid,
        "ErrorCode": "NoError",
    })))
}

async fn video_stream(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    Query(_q): Query<HashMap<String, String>>,
) -> Response {
    stream_file(&s.pool, &id, "video").await
}

async fn audio_stream(State(s): State<JellyfinState>, Path(id): Path<String>) -> Response {
    stream_file(&s.pool, &id, "audio").await
}

fn video_content_type(path: &str) -> &'static str {
    match container_of(path).as_str() {
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        _ => "video/octet-stream",
    }
}

async fn stream_file(pool: &Option<SqlitePool>, id: &str, kind: &str) -> Response {
    if id == "sample" {
        let path = std::path::PathBuf::from("/tmp/opencode/sample.mp4");
        if !path.exists() {
            let _ = std::process::Command::new("ffmpeg")
                .args([
                    "-y",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc=duration=5:size=320x240:rate=30",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=1000:duration=5",
                    "-shortest",
                    path.to_str().unwrap(),
                ])
                .status();
        }
        if let Ok(data) = std::fs::read(&path) {
            let ct = if kind == "audio" {
                "audio/octet-stream"
            } else {
                "video/mp4"
            };
            return (StatusCode::OK, [("Content-Type", ct)], data).into_response();
        }
    }
    let items = load_items(pool).await;
    if let Some(it) = find_item(&items, id) {
        match tokio::fs::read(&it.path).await {
            Ok(data) => {
                let ct = if kind == "audio" {
                    "audio/octet-stream"
                } else {
                    video_content_type(&it.path)
                };
                (StatusCode::OK, [("Content-Type", ct)], data).into_response()
            }
            Err(_) => StatusCode::NOT_FOUND.into_response(),
        }
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

fn synthetic_playlist(id: &str) -> Response {
    let body = format!(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:10\n#EXTINF:10.0,\n/Videos/{id}/stream?static=true\n#EXT-X-ENDLIST\n"
    );
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")],
        body,
    )
        .into_response()
}

fn playlist_response(data: Vec<u8>) -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")],
        data,
    )
        .into_response()
}

/// Start a transcode for this item if one is not already healthy.
fn ensure_transcode_session(state: &JellyfinState, item: &DbItem) {
    let Ok(mut registry) = state.registry.lock() else {
        return;
    };

    if let Some(session) = registry.get_mut(&item.id)
        && (session.playlist_exists() || session.is_running())
    {
        return;
    }

    if let Some(mut stale) = registry.remove(&item.id) {
        stale.cleanup();
    }

    let base = streaming::transcode_base();
    match TranscodeSession::with_base(&item.id, &base) {
        Ok(mut session) => match session.start_hls(&item.path) {
            Ok(()) => {
                registry.insert(item.id.clone(), session);
            }
            Err(err) => {
                tracing::warn!(item = %item.id, error = %err, "failed to start transcode");
            }
        },
        Err(err) => {
            tracing::warn!(item = %item.id, error = %err, "failed to create transcode dir");
        }
    }
}

fn transcode_playlist_path(state: &JellyfinState, id: &str) -> Option<PathBuf> {
    let registry = state.registry.lock().ok()?;
    registry.get(id).map(|session| session.playlist_path())
}

/// Wait for ffmpeg to write the playlist. Stop early when ffmpeg exits, so an
/// invalid input does not hold the request for the full timeout.
async fn wait_for_playlist(state: &JellyfinState, id: &str, attempts: u32) -> bool {
    for attempt in 0..attempts {
        if transcode_playlist_path(state, id).is_some_and(|p| p.exists()) {
            return true;
        }
        if attempt % 5 == 4 {
            let running = state
                .registry
                .lock()
                .ok()
                .and_then(|mut registry| registry.get_mut(id).map(|s| s.is_running()))
                .unwrap_or(false);
            if !running {
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    transcode_playlist_path(state, id).is_some_and(|p| p.exists())
}

async fn video_master(State(s): State<JellyfinState>, Path(id): Path<String>) -> Response {
    let items = load_items(&s.pool).await;
    let Some(item) = find_item(&items, &id) else {
        return synthetic_playlist(&id);
    };
    if !FsPath::new(&item.path).exists() {
        return synthetic_playlist(&id);
    }

    ensure_transcode_session(&s, item);
    if wait_for_playlist(&s, &id, 100).await
        && let Some(playlist) = transcode_playlist_path(&s, &id)
        && let Ok(data) = tokio::fs::read(&playlist).await
    {
        return playlist_response(data);
    }
    synthetic_playlist(&id)
}

async fn video_segment(
    State(s): State<JellyfinState>,
    Path((id, segment)): Path<(String, String)>,
) -> Response {
    if segment.contains("..") || segment.contains('/') || segment.contains('\\') {
        return StatusCode::NOT_FOUND.into_response();
    }
    let work_dir = s
        .registry
        .lock()
        .ok()
        .and_then(|registry| registry.get(&id).map(|session| session.work_dir.clone()));
    let Some(work_dir) = work_dir else {
        return StatusCode::NOT_FOUND.into_response();
    };

    match tokio::fs::read(work_dir.join(&segment)).await {
        Ok(data) => {
            let content_type = if segment.ends_with(".m3u8") {
                "application/vnd.apple.mpegurl"
            } else if segment.ends_with(".mp4") {
                "video/mp4"
            } else {
                "video/iso.segment"
            };
            (StatusCode::OK, [(header::CONTENT_TYPE, content_type)], data).into_response()
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize, Default)]
struct SessionReport {
    #[serde(rename = "PlaySessionId", default)]
    play_session_id: Option<String>,
    #[serde(rename = "ItemId", default)]
    item_id: Option<String>,
    #[serde(rename = "MediaSourceId", default)]
    _media_source_id: Option<String>,
}

fn parse_session_report(body: &Bytes) -> SessionReport {
    if body.is_empty() {
        SessionReport::default()
    } else {
        serde_json::from_slice(body).unwrap_or_default()
    }
}

async fn sessions_list(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let sessions: Vec<serde_json::Value> = s
        .play_sessions
        .lock()
        .map(|map| {
            map.values()
                .map(|session| {
                    json!({
                        "Id": session.play_session_id,
                        "PlaySessionId": session.play_session_id,
                        "ItemId": session.item_id,
                        "NowPlayingItem": { "Id": session.item_id },
                        "PlayState": { "PositionTicks": 0, "IsPaused": false },
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Json(json!(sessions))
}

async fn session_playing(State(s): State<JellyfinState>, body: Bytes) -> StatusCode {
    let report = parse_session_report(&body);
    let Some(item_id) = report.item_id else {
        return StatusCode::NO_CONTENT;
    };
    if let Ok(mut sessions) = s.play_sessions.lock() {
        let play_session_id = report
            .play_session_id
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        sessions.insert(
            play_session_id.clone(),
            TrackedSession {
                play_session_id,
                item_id,
            },
        );
    }
    StatusCode::NO_CONTENT
}

async fn session_progress(State(s): State<JellyfinState>, body: Bytes) -> StatusCode {
    let report = parse_session_report(&body);
    if let (Some(item_id), Some(play_session_id)) = (report.item_id, report.play_session_id)
        && let Ok(mut sessions) = s.play_sessions.lock()
    {
        sessions
            .entry(play_session_id.clone())
            .or_insert(TrackedSession {
                play_session_id,
                item_id,
            });
    }
    StatusCode::NO_CONTENT
}

async fn session_stopped(State(s): State<JellyfinState>, body: Bytes) -> StatusCode {
    let report = parse_session_report(&body);
    if let Ok(mut sessions) = s.play_sessions.lock() {
        if let Some(play_session_id) = &report.play_session_id {
            sessions.remove(play_session_id);
        } else if let Some(item_id) = &report.item_id {
            sessions.retain(|_, session| &session.item_id != item_id);
        }
    }
    if let Some(item_id) = report.item_id {
        streaming::remove_session(&s.registry, &item_id);
    }
    StatusCode::NO_CONTENT
}

async fn user_data_get(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let _ = s;
    Json(json!({
        "ItemId": id,
        "Played": false,
        "PlaybackPositionTicks": 0,
        "PlayCount": 0,
        "IsFavorite": false,
    }))
}

async fn user_data_post(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    _body: Bytes,
) -> Json<serde_json::Value> {
    let _ = s;
    Json(json!({
        "ItemId": id,
        "Played": false,
        "PlaybackPositionTicks": 0,
        "PlayCount": 0,
        "IsFavorite": false,
    }))
}

async fn ws_upgrade(mut req: Request) -> Response {
    let key = req
        .headers()
        .get("Sec-WebSocket-Key")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
        .to_string();
    let accept = ws_accept(&key);
    let on_upgrade = req.extensions_mut().remove::<hyper::upgrade::OnUpgrade>();

    if let Some(on_upgrade) = on_upgrade {
        tokio::spawn(async move {
            if let Ok(upgraded) = on_upgrade.await {
                let io = hyper_util::rt::TokioIo::new(upgraded);
                handle_ws(io).await;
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

async fn handle_ws(mut io: hyper_util::rt::TokioIo<hyper::upgrade::Upgraded>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    loop {
        let mut header = [0u8; 2];
        if io.read_exact(&mut header).await.is_err() {
            break;
        }
        let opcode = header[0] & 0x0F;
        let masked = header[1] & 0x80 != 0;
        let mut len = (header[1] & 0x7F) as usize;
        if len == 126 {
            let mut ext = [0u8; 2];
            if io.read_exact(&mut ext).await.is_err() {
                break;
            }
            len = u16::from_be_bytes(ext) as usize;
        } else if len == 127 {
            let mut ext = [0u8; 8];
            if io.read_exact(&mut ext).await.is_err() {
                break;
            }
            len = u64::from_be_bytes(ext) as usize;
        }
        let mut mask = [0u8; 4];
        if masked && io.read_exact(&mut mask).await.is_err() {
            break;
        }
        let mut payload = vec![0u8; len];
        if io.read_exact(&mut payload).await.is_err() {
            break;
        }
        if masked {
            for i in 0..len {
                payload[i] ^= mask[i % 4];
            }
        }
        match opcode {
            0x8 => {
                let _ = io.write_all(&[0x88, 0x00]).await;
                let _ = io.flush().await;
                break;
            }
            0x9 => {
                // pong
                let mut frame = Vec::with_capacity(2 + payload.len());
                frame.push(0x8A);
                if payload.len() < 126 {
                    frame.push(payload.len() as u8);
                } else {
                    frame.push(126);
                    frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
                }
                frame.extend_from_slice(&payload);
                let _ = io.write_all(&frame).await;
                let _ = io.flush().await;
            }
            0x1 | 0x2 => {
                let mut frame = Vec::with_capacity(2 + payload.len());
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
                frame.extend_from_slice(&payload);
                let _ = io.write_all(&frame).await;
                let _ = io.flush().await;
            }
            _ => {}
        }
    }
}
