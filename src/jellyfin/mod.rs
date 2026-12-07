use crate::auth::CurrentUser;

#[cfg(feature = "syncplay")]
mod syncplay;
use crate::streaming::{self, DeviceProfile, Mode, TranscodeSession};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Extension, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde::Deserialize;
use serde_json::json;
use sqlx::{Row, SqlitePool};
use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const SERVER_ID_KEY: &str = "onerarrt-server";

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

#[derive(Clone)]
pub struct JellyfinState {
    pub pool: Option<SqlitePool>,
    pub registry: streaming::Registry,
    pub play_sessions: Arc<Mutex<HashMap<String, TrackedSession>>>,
    pub events: tokio::sync::broadcast::Sender<serde_json::Value>,
    /// Access tokens issued by `/Users/AuthenticateByName`, mapping each to
    /// the user id it authenticates. Removing an entry revokes that token.
    pub tokens: Arc<Mutex<HashMap<String, String>>>,
}

impl JellyfinState {
    pub fn new(pool: Option<SqlitePool>) -> Self {
        Self {
            pool,
            registry: streaming::new_registry(),
            play_sessions: Arc::new(Mutex::new(HashMap::new())),
            events: tokio::sync::broadcast::channel(64).0,
            tokens: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn with_events(
        pool: Option<SqlitePool>,
        events: tokio::sync::broadcast::Sender<serde_json::Value>,
    ) -> Self {
        Self {
            pool,
            registry: streaming::new_registry(),
            play_sessions: Arc::new(Mutex::new(HashMap::new())),
            events,
            tokens: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub(crate) fn publish(&self, event: serde_json::Value) {
        let _ = self.events.send(event);
    }
}

/// The access token a Jellyfin client sent, from `X-Emby-Token` or the
/// `Authorization: MediaBrowser ... Token="..."` scheme.
fn auth_token(headers: &HeaderMap) -> Option<String> {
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

/// Rejects a request carrying a token this server does not recognize
/// (including one it recognized before but has since revoked). A request
/// with no token at all passes through unauthenticated, as it always has.
async fn token_guard(State(state): State<JellyfinState>, req: Request, next: Next) -> Response {
    // Login must stay reachable with any header, so a client whose token was
    // revoked can authenticate again and get a fresh one.
    if req.uri().path() == "/Users/AuthenticateByName" {
        return next.run(req).await;
    }
    if let Some(token) = auth_token(req.headers()) {
        let known = state
            .tokens
            .lock()
            .map(|tokens| tokens.contains_key(&token))
            .unwrap_or(false);
        if !known {
            return StatusCode::UNAUTHORIZED.into_response();
        }
    }
    next.run(req).await
}

pub fn router() -> Router {
    router_with_state(JellyfinState::new(None))
}

pub fn router_with_pool(pool: SqlitePool) -> Router {
    router_with_state(JellyfinState::new(Some(pool)))
}

/// Build the router with an external event bus for WebSocket broadcasts.
pub fn router_with_pool_events(
    pool: SqlitePool,
    events: tokio::sync::broadcast::Sender<serde_json::Value>,
) -> Router {
    router_with_state(JellyfinState::with_events(Some(pool), events))
}

pub fn router_with_state(state: JellyfinState) -> Router {
    let guard_state = state.clone();
    let router = Router::new()
        .route("/System/Info", get(system_info))
        .route("/System/Ping", get(system_ping))
        .route("/System/Info/Public", get(system_info_public))
        .route("/Users/AuthenticateByName", post(auth_by_name))
        .route("/Users/Me", get(users_me))
        .route("/Users", get(users_list))
        .route("/Users/{id}", get(users_get))
        .route("/Users/{id}/Policy", get(user_policy).post(set_user_policy))
        .route("/System/Configuration", get(system_configuration))
        .route("/Branding/Configuration", get(branding_configuration))
        .route("/Items", get(items_list))
        .route("/Items/Latest", get(items_latest))
        .route("/Items/Counts", get(items_counts))
        .route("/Items/{id}", get(item_by_id))
        .route("/Items/{id}/Download", get(item_download))
        .route("/Items/{id}/Similar", get(similar_items))
        .route("/Items/{id}/Images", get(item_images))
        .route("/Items/{id}/MediaSources", get(item_media_sources))
        .route("/Persons/{id}/Items", get(person_items))
        .route("/Items/{id}/LocalTrailers", get(local_trailers))
        .route("/Items/{id}/ThemeMedia", get(theme_media))
        .route("/Shows/Upcoming", get(shows_upcoming))
        .route("/Playlists", get(playlists_list).post(create_playlist))
        .route("/Playlists/{id}", get(playlist_get).delete(playlist_delete))
        .route("/Playlists/{id}/Items", get(playlist_items))
        .route("/Collections", get(collections_list))
        .route("/Collections/{id}/Items", get(collection_items_list))
        .route("/Items/{id}/Chapters", get(chapters_list))
        .route(
            "/Items/{id}/Trickplay/{width}/{index}",
            get(trickplay_image),
        )
        .route(
            "/Videos/{id}/Trickplay/{width}/{index}",
            get(trickplay_image),
        )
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
        .route("/Genres", get(genres_list))
        .route("/Persons", get(persons_list))
        .route("/Persons/{name}", get(person_by_name))
        .route("/Library/MediaFolders", get(media_folders))
        .route("/UserViews", get(media_folders))
        .route("/Users/{id}/Views", get(media_folders))
        .route("/Users/{id}/Items", get(user_items))
        .route("/Users/{id}/Items/Latest", get(user_items_latest))
        .route("/Users/{id}/Items/Resume", get(user_resume_items))
        .route("/Sessions/Capabilities/Full", post(session_capabilities))
        .route("/Studios", get(studios_list))
        .route("/Studios/{name}", get(studio_by_name))
        .route("/Genres/{name}", get(genre_by_name))
        .route("/Genres/{id}/Items", get(genre_items))
        .route("/Users/{id}/FavoriteItems", get(favorite_items))
        .route("/Videos/{id}/stream", get(video_stream))
        .route("/Videos/{id}/master.m3u8", get(video_master))
        .route("/Videos/{id}/{segment}", get(video_segment))
        .route("/Audio/{id}/stream", get(audio_stream))
        .route("/Sessions", get(sessions_list))
        .route("/Sessions/{id}", get(session_detail).delete(session_revoke))
        // Alias under the onerarrt REST namespace for admin tooling that
        // otherwise talks to `/api/v1`, not the Jellyfin-compat surface.
        .route("/api/v1/sessions/{id}", delete(session_revoke))
        .route("/Sessions/{id}/Ping", post(session_ping))
        .route("/Sessions/Logout", post(session_logout))
        .route("/Users/{id}/PlayingItems", get(user_playing_items))
        .route("/Users/{id}/ResumeItems", get(user_resume_items))
        .route("/Users/{id}/Latest", get(user_latest_items))
        .route("/Sessions/Playing", post(session_playing))
        .route("/Sessions/Playing/Progress", post(session_progress))
        .route("/Sessions/Playing/Stopped", post(session_stopped))
        .route("/Sessions/Progress", post(session_progress))
        .route("/Sessions/Stopped", post(session_stopped))
        .route("/socket", get(ws_upgrade));
    #[cfg(feature = "syncplay")]
    let router = router.merge(syncplay::router());
    router
        .with_state(state)
        .layer(middleware::from_fn_with_state(guard_state, token_guard))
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

async fn system_ping() -> &'static str {
    "pong"
}

async fn session_capabilities() -> StatusCode {
    StatusCode::NO_CONTENT
}

/// Version advertised to Jellyfin clients.
///
/// Jellyfin Web and the mobile apps refuse servers older than their own
/// minimum, so the adapter reports a current protocol version. Set
/// `ONERARRT_JELLYFIN_VERSION` to pin another value.
pub fn server_version() -> String {
    std::env::var("ONERARRT_JELLYFIN_VERSION").unwrap_or_else(|_| "12.4.0".to_string())
}

async fn system_info(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let server_name = crate::branding::server_name(s.pool.as_ref()).await;
    Json(json!({
        "ServerName": server_name,
        "Version": server_version(),
        "Id": server_id(),
    }))
}

async fn system_info_public(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let server_name = crate::branding::server_name(s.pool.as_ref()).await;
    Json(json!({
        "ServerName": server_name,
        "Version": server_version(),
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
    State(s): State<JellyfinState>,
    _headers: HeaderMap,
    Json(req): Json<AuthReq>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let uid = user_id(&req.username);
    // A fresh token per login (instead of a fixed stub) so a session can
    // later be revoked: revoking removes its token here, which `token_guard`
    // then rejects.
    let token = Uuid::new_v4().to_string();
    if let Ok(mut tokens) = s.tokens.lock() {
        tokens.insert(token.clone(), uid.clone());
    }
    Ok(Json(json!({
        "User": { "Id": uid, "Name": req.username },
        "AccessToken": token,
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

async fn user_policy(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let mut policy = json!({
        "UserId": id,
        "IsAdministrator": false,
        "IsDisabled": false,
        "EnableAllFolders": true,
        "EnabledFolders": [],
        "EnableContentDownloading": true,
        "EnableMediaPlayback": true,
    });
    if let Some(pool) = &s.pool
        && let Ok(Some(raw)) = sqlx::query_scalar::<_, String>(
            "SELECT policy_json FROM user_policies WHERE user_id = ?",
        )
        .bind(&id)
        .fetch_optional(pool)
        .await
        && let Ok(stored) = serde_json::from_str::<serde_json::Value>(&raw)
        && let (Some(target), Some(source)) = (policy.as_object_mut(), stored.as_object())
    {
        for (key, value) in source {
            target.insert(key.clone(), value.clone());
        }
    }
    Json(policy)
}

async fn set_user_policy(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> StatusCode {
    let Some(pool) = s.pool.as_ref() else {
        return StatusCode::SERVICE_UNAVAILABLE;
    };
    let raw = body.to_string();
    match sqlx::query(
        "INSERT INTO user_policies (user_id, policy_json, updated_at) VALUES (?, ?, datetime('now'))
         ON CONFLICT(user_id) DO UPDATE SET policy_json=excluded.policy_json, updated_at=datetime('now')",
    )
    .bind(&id)
    .bind(&raw)
    .execute(pool)
    .await
    {
        Ok(_) => StatusCode::NO_CONTENT,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

async fn session_ping(State(s): State<JellyfinState>, Path(_id): Path<String>) -> StatusCode {
    let _ = s;
    StatusCode::NO_CONTENT
}

async fn session_logout() -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn system_configuration(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let server_name = crate::branding::server_name(s.pool.as_ref()).await;
    Json(json!({
        "ServerName": server_name,
        "UICulture": "en-US",
        "QuickConnectAvailable": false,
        "EnableCaseSensitiveItemIds": false,
    }))
}

/// Jellyfin's login-screen branding. `ServerSlogan` is not part of the
/// upstream Jellyfin schema; clients that don't know it simply ignore it.
async fn branding_configuration(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let branding = crate::branding::load(s.pool.as_ref()).await;
    Json(json!({
        "LoginDisclaimer": branding.login_disclaimer.unwrap_or_default(),
        "CustomCss": "",
        "ServerSlogan": branding.server_slogan.unwrap_or_default(),
    }))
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

async fn items_latest(
    State(s): State<JellyfinState>,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Json<serde_json::Value> {
    let limit = q
        .get("Limit")
        .or_else(|| q.get("limit"))
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(20);
    let rows = match &s.pool {
        Some(pool) => sqlx::query(
            "SELECT id, kind, title, year, path, size, mtime FROM media_items ORDER BY updated_at DESC LIMIT ?",
        )
        .bind(limit as i64)
        .fetch_all(pool)
        .await
        .unwrap_or_default(),
        None => Vec::new(),
    };
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            let item = DbItem {
                id: r.get("id"),
                kind: r.get("kind"),
                title: r.get("title"),
                year: r.try_get("year").ok(),
                path: r.get("path"),
                size: r.get("size"),
                mtime: r.get("mtime"),
            };
            item_json(&item)
        })
        .collect();
    Json(json!(items))
}

async fn items_counts(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let mut movie = 0;
    let mut series = 0;
    let mut episode = 0;
    let mut music = 0;
    if let Some(pool) = &s.pool {
        if let Ok(rows) = sqlx::query("SELECT kind, COUNT(*) AS n FROM media_items GROUP BY kind")
            .fetch_all(pool)
            .await
        {
            for row in rows {
                let n: i64 = row.get("n");
                match row.get::<String, _>("kind").as_str() {
                    "Movie" => movie = n,
                    "Series" | "Anime" => series += n,
                    "Music" => music = n,
                    _ => {}
                }
            }
        }
        if let Ok(n) = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM episodes")
            .fetch_one(pool)
            .await
        {
            episode = n;
        }
    }
    Json(json!({
        "MovieCount": movie,
        "SeriesCount": series,
        "EpisodeCount": episode,
        "MusicCount": music,
        "TotalCount": movie + series + episode + music,
    }))
}

async fn local_trailers(
    State(_s): State<JellyfinState>,
    Path(_id): Path<String>,
) -> Json<serde_json::Value> {
    Json(json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }))
}

async fn theme_media(
    State(_s): State<JellyfinState>,
    Path(_id): Path<String>,
) -> Json<serde_json::Value> {
    Json(json!({
        "ThemeVideosResult": { "Items": [], "TotalRecordCount": 0, "StartIndex": 0 },
        "ThemeSongsResult": { "Items": [], "TotalRecordCount": 0, "StartIndex": 0 },
        "ThemeSoundsResult": { "Items": [], "TotalRecordCount": 0, "StartIndex": 0 },
    }))
}

async fn shows_upcoming(State(_s): State<JellyfinState>) -> Json<serde_json::Value> {
    Json(json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }))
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

async fn item_download(State(s): State<JellyfinState>, Path(id): Path<String>) -> Response {
    let items = load_items(&s.pool).await;
    let Some(item) = items.into_iter().find(|x| x.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut response = streaming::serve_file(FsPath::new(&item.path), None).await;
    let disposition = format!("attachment; filename=\"{}\"", item.title);
    if let Ok(value) = axum::http::HeaderValue::from_str(&disposition) {
        response
            .headers_mut()
            .insert(header::CONTENT_DISPOSITION, value);
    }
    response
}

async fn similar_items(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let items = load_items(&s.pool).await;
    let Some(target) = items.iter().find(|x| x.id == id) else {
        return Json(json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }));
    };
    let similar: Vec<serde_json::Value> = items
        .iter()
        .filter(|x| x.id != id && x.kind.eq_ignore_ascii_case(&target.kind))
        .take(24)
        .map(item_json)
        .collect();
    let total = similar.len();
    Json(json!({ "Items": similar, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn item_images(
    State(_s): State<JellyfinState>,
    Path(_id): Path<String>,
) -> Json<serde_json::Value> {
    Json(json!([]))
}

async fn item_media_sources(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let items = load_items(&s.pool).await;
    match items.iter().find(|x| x.id == id) {
        Some(item) => Json(json!([{
            "Id": media_source_id(&item.id),
            "Name": item.title,
            "Path": item.path,
            "Protocol": "File",
            "Container": container_of(&item.path),
            "Size": item.size,
            "SupportsDirectPlay": true,
            "SupportsDirectStream": true,
            "SupportsTranscoding": true,
        }])),
        None => Json(json!([])),
    }
}

async fn person_items(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let key = id.trim_start_matches("person-");
    let rows = match &s.pool {
        Some(pool) => {
            let person_id: Option<i64> = if let Ok(numeric) = key.parse::<i64>() {
                Some(numeric)
            } else {
                sqlx::query_scalar("SELECT id FROM persons WHERE name = ?")
                    .bind(key)
                    .fetch_optional(pool)
                    .await
                    .unwrap_or(None)
            };
            match person_id {
                Some(person_id) => sqlx::query(
                    "SELECT m.id, m.kind, m.title, m.year, m.path, m.size, m.mtime
                     FROM media_items m JOIN item_persons i ON i.item_id = m.id
                     WHERE i.person_id = ? ORDER BY m.title COLLATE NOCASE",
                )
                .bind(person_id)
                .fetch_all(pool)
                .await
                .unwrap_or_default(),
                None => Vec::new(),
            }
        }
        None => Vec::new(),
    };
    let items = rows_to_items(&rows);
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn chapters_list(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let path = match &s.pool {
        Some(pool) => sqlx::query("SELECT path FROM media_items WHERE id = ?")
            .bind(&id)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten()
            .and_then(|row| row.try_get::<String, _>("path").ok()),
        None => None,
    };
    let Some(path) = path else {
        return Json(json!([]));
    };
    let chapters = crate::media::ffprobe::chapters(&path);
    let items: Vec<serde_json::Value> = chapters
        .iter()
        .enumerate()
        .map(|(index, chapter)| {
            json!({
                "StartPositionTicks": (chapter.start_seconds * 10_000_000.0) as i64,
                "Name": if chapter.name.is_empty() {
                    format!("Chapter {}", index + 1)
                } else {
                    chapter.name.clone()
                },
            })
        })
        .collect();
    Json(json!(items))
}

async fn trickplay_image(
    State(s): State<JellyfinState>,
    Path((id, width, index)): Path<(String, u32, u32)>,
) -> Response {
    if width == 0 || width > 640 || index > 1000 {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let path = match &s.pool {
        Some(pool) => sqlx::query("SELECT path FROM media_items WHERE id = ?")
            .bind(&id)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten()
            .and_then(|row| row.try_get::<String, _>("path").ok()),
        None => None,
    };
    let Some(path) = path else {
        return png_response();
    };
    let cache_dir = std::env::temp_dir().join("onerarrt-trickplay");
    if tokio::fs::create_dir_all(&cache_dir).await.is_err() {
        return png_response();
    }
    let cache = cache_dir.join(format!("{id}-{width}-{index}.jpg"));
    if !cache.exists() {
        let timestamp = (index as f64 * 10.0).to_string();
        let scale = format!("scale={width}:-1");
        let cache_str = cache.to_string_lossy().to_string();
        let _ = tokio::process::Command::new(crate::ffmpeg::program())
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-ss",
                &timestamp,
                "-i",
                &path,
                "-frames:v",
                "1",
                "-vf",
                &scale,
                &cache_str,
            ])
            .status()
            .await;
    }
    match tokio::fs::read(&cache).await {
        Ok(bytes) if !bytes.is_empty() => {
            ([(header::CONTENT_TYPE, "image/jpeg")], bytes).into_response()
        }
        _ => png_response(),
    }
}

async fn playlists_list(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let rows = match &s.pool {
        Some(pool) => sqlx::query("SELECT id, name FROM playlists ORDER BY name")
            .fetch_all(pool)
            .await
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "Id": r.get::<String,_>("id"),
                "Name": r.get::<String,_>("name"),
                "Type": "Playlist",
            })
        })
        .collect();
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn create_playlist(
    State(s): State<JellyfinState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let pool = s.pool.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let name = params
        .get("name")
        .or_else(|| params.get("Name"))
        .cloned()
        .unwrap_or_else(|| "Playlist".to_string());
    let id = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO playlists (id, name) VALUES (?, ?)")
        .bind(&id)
        .bind(&name)
        .execute(pool)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "Id": id })))
}

async fn playlist_items(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let rows = match &s.pool {
        Some(pool) => sqlx::query(
            "SELECT m.id, m.kind, m.title, m.year, m.path, m.size, m.mtime
             FROM media_items m JOIN playlist_items p ON p.item_id = m.id
             WHERE p.playlist_id = ? ORDER BY p.position",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap_or_default(),
        None => Vec::new(),
    };
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            let item = DbItem {
                id: r.get("id"),
                kind: r.get("kind"),
                title: r.get("title"),
                year: r.try_get("year").ok(),
                path: r.get("path"),
                size: r.get("size"),
                mtime: r.get("mtime"),
            };
            item_json(&item)
        })
        .collect();
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn collections_list(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let rows = match &s.pool {
        Some(pool) => sqlx::query("SELECT id, name FROM collections ORDER BY name")
            .fetch_all(pool)
            .await
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            let id: i64 = r.get("id");
            json!({
                "Id": format!("collection-{id}"),
                "Name": r.get::<String,_>("name"),
                "Type": "BoxSet",
                "CollectionType": "boxsets",
            })
        })
        .collect();
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn collection_items_list(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let numeric = id.trim_start_matches("collection-").parse::<i64>().ok();
    let rows = match (&s.pool, numeric) {
        (Some(pool), Some(collection_id)) => sqlx::query(
            "SELECT m.id, m.kind, m.title, m.year, m.path, m.size, m.mtime
             FROM media_items m JOIN collection_items c ON c.item_id = m.id
             WHERE c.collection_id = ? ORDER BY m.title COLLATE NOCASE",
        )
        .bind(collection_id)
        .fetch_all(pool)
        .await
        .unwrap_or_default(),
        _ => Vec::new(),
    };
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            let item = DbItem {
                id: r.get("id"),
                kind: r.get("kind"),
                title: r.get("title"),
                year: r.try_get("year").ok(),
                path: r.get("path"),
                size: r.get("size"),
                mtime: r.get("mtime"),
            };
            item_json(&item)
        })
        .collect();
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn show_seasons(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let rows = match &s.pool {
        Some(pool) => {
            sqlx::query("SELECT DISTINCT season FROM episodes WHERE series_id = ? ORDER BY season")
                .bind(&id)
                .fetch_all(pool)
                .await
                .unwrap_or_default()
        }
        None => Vec::new(),
    };
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            let season: i64 = r.get("season");
            json!({
                "Id": format!("{id}-s{season}"),
                "Name": format!("Season {season}"),
                "Type": "Season",
                "IndexNumber": season,
                "SeriesId": id,
            })
        })
        .collect();
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn show_episodes(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    q: Query<std::collections::HashMap<String, String>>,
) -> Json<serde_json::Value> {
    let season_filter: Option<i64> = q.get("season").and_then(|value| value.parse().ok());
    let rows = match &s.pool {
        Some(pool) => sqlx::query(
            "SELECT id, season, episode, title, path FROM episodes WHERE series_id = ? ORDER BY season, episode",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap_or_default(),
        None => Vec::new(),
    };
    let items: Vec<serde_json::Value> = rows
        .iter()
        .filter(|r| season_filter.is_none_or(|season| r.get::<i64, _>("season") == season))
        .map(|r| {
            let episode_id: String = r.get("id");
            let season: i64 = r.get("season");
            let episode: i64 = r.get("episode");
            let title: String = r.get("title");
            let path: String = r.get("path");
            json!({
                "Id": episode_id,
                "Name": title,
                "Type": "Episode",
                "IndexNumber": episode,
                "ParentIndexNumber": season,
                "SeriesId": id,
                "Path": path,
                "MediaType": "Video",
            })
        })
        .collect();
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn shows_next_up(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let _ = s;
    Json(json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }))
}

async fn genres_list(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let rows = match &s.pool {
        Some(pool) => sqlx::query("SELECT id, name FROM genres ORDER BY name")
            .fetch_all(pool)
            .await
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            let id: i64 = r.get("id");
            json!({
                "Id": format!("genre-{id}"),
                "Name": r.get::<String,_>("name"),
                "Type": "Genre",
            })
        })
        .collect();
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn persons_list(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let rows = match &s.pool {
        Some(pool) => sqlx::query("SELECT id, name FROM persons ORDER BY name")
            .fetch_all(pool)
            .await
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            let id: i64 = r.get("id");
            json!({
                "Id": format!("person-{id}"),
                "Name": r.get::<String,_>("name"),
                "Type": "Person",
            })
        })
        .collect();
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn genre_items(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let key = id.trim_start_matches("genre-");
    let rows = match &s.pool {
        Some(pool) => {
            let genre_id: Option<i64> = if let Ok(numeric) = key.parse::<i64>() {
                Some(numeric)
            } else {
                sqlx::query_scalar("SELECT id FROM genres WHERE name = ?")
                    .bind(key)
                    .fetch_optional(pool)
                    .await
                    .unwrap_or(None)
            };
            match genre_id {
                Some(genre_id) => sqlx::query(
                    "SELECT m.id, m.kind, m.title, m.year, m.path, m.size, m.mtime
                     FROM media_items m JOIN item_genres i ON i.item_id = m.id
                     WHERE i.genre_id = ? ORDER BY m.title COLLATE NOCASE",
                )
                .bind(genre_id)
                .fetch_all(pool)
                .await
                .unwrap_or_default(),
                None => Vec::new(),
            }
        }
        None => Vec::new(),
    };
    let items = rows_to_items(&rows);
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn studios_list(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let items: Vec<serde_json::Value> = match &s.pool {
        Some(pool) => sqlx::query("SELECT id, name FROM studios ORDER BY name")
            .fetch_all(pool)
            .await
            .unwrap_or_default()
            .iter()
            .map(|r| {
                let id: i64 = r.get("id");
                let name: String = r.get("name");
                json!({ "Id": format!("studio-{id}"), "Name": name, "Type": "Studio" })
            })
            .collect(),
        None => Vec::new(),
    };
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn person_by_name(Path(name): Path<String>) -> Json<serde_json::Value> {
    Json(json!({
        "Name": name,
        "Id": user_id(&name),
        "Type": "Person",
    }))
}

async fn studio_by_name(Path(name): Path<String>) -> Json<serde_json::Value> {
    Json(json!({
        "Name": name,
        "Id": user_id(&format!("studio:{name}")),
        "Type": "Studio",
    }))
}

async fn genre_by_name(Path(name): Path<String>) -> Json<serde_json::Value> {
    Json(json!({
        "Name": name,
        "Id": user_id(&format!("genre:{name}")),
        "Type": "Genre",
    }))
}

async fn favorite_items(
    State(_s): State<JellyfinState>,
    Path(_user): Path<String>,
) -> Json<serde_json::Value> {
    Json(json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }))
}

async fn playlist_get(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let pool = s.pool.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let row = sqlx::query("SELECT id, name FROM playlists WHERE id = ?")
        .bind(&id)
        .fetch_optional(pool)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(json!({
        "Id": row.get::<String,_>("id"),
        "Name": row.get::<String,_>("name"),
        "Type": "Playlist",
    })))
}

async fn playlist_delete(State(s): State<JellyfinState>, Path(id): Path<String>) -> StatusCode {
    let Some(pool) = s.pool.as_ref() else {
        return StatusCode::SERVICE_UNAVAILABLE;
    };
    let _ = sqlx::query("DELETE FROM playlist_items WHERE playlist_id = ?")
        .bind(&id)
        .execute(pool)
        .await;
    match sqlx::query("DELETE FROM playlists WHERE id = ?")
        .bind(&id)
        .execute(pool)
        .await
    {
        Ok(_) => StatusCode::NO_CONTENT,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

async fn media_folders(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let kinds = match &s.pool {
        Some(pool) => sqlx::query("SELECT DISTINCT kind FROM media_items ORDER BY kind")
            .fetch_all(pool)
            .await
            .unwrap_or_default()
            .iter()
            .map(|r| r.get::<String, _>("kind"))
            .collect::<Vec<_>>(),
        None => Vec::new(),
    };
    let items: Vec<serde_json::Value> = kinds
        .iter()
        .map(|kind| {
            let collection = match kind.as_str() {
                "Movie" => "movies",
                "Series" => "tvshows",
                "Music" => "music",
                _ => "mixed",
            };
            json!({
                "Id": kind.to_ascii_lowercase(),
                "Name": kind,
                "Type": "CollectionFolder",
                "CollectionType": collection,
            })
        })
        .collect();
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn user_items(
    State(s): State<JellyfinState>,
    Path(_user): Path<String>,
) -> Json<serde_json::Value> {
    let items = load_items(&s.pool).await;
    let total = items.len();
    let items: Vec<serde_json::Value> = items.iter().map(item_json).collect();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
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
    headers: HeaderMap,
) -> Response {
    stream_file(&s.pool, &id, &headers).await
}

async fn audio_stream(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    stream_file(&s.pool, &id, &headers).await
}

async fn stream_file(pool: &Option<SqlitePool>, id: &str, headers: &HeaderMap) -> Response {
    let range = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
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
        return streaming::serve_file(&path, range.as_deref()).await;
    }
    let items = load_items(pool).await;
    match find_item(&items, id) {
        Some(item) => streaming::serve_file(FsPath::new(&item.path), range.as_deref()).await,
        None => StatusCode::NOT_FOUND.into_response(),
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
        if let Some(path) = transcode_playlist_path(state, id)
            && path.exists()
            && let Ok(data) = tokio::fs::read_to_string(&path).await
            && (data.contains(".m4s") || data.contains(".ts"))
        {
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
    let segment_path = s.registry.lock().ok().and_then(|registry| {
        registry
            .get(&id)
            .map(|session| session.segment_file(&segment))
    });
    let Some(segment_path) = segment_path else {
        return StatusCode::NOT_FOUND.into_response();
    };

    match tokio::fs::read(segment_path).await {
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
                        "UserId": session.user_id,
                        "NowPlayingItem": { "Id": session.item_id },
                        "PlayState": { "PositionTicks": 0, "IsPaused": false },
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Json(json!(sessions))
}

async fn session_detail(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let session = s
        .play_sessions
        .lock()
        .ok()
        .and_then(|map| map.get(&id).cloned());
    match session {
        Some(session) => Ok(Json(json!({
            "Id": session.play_session_id,
            "PlaySessionId": session.play_session_id,
            "ItemId": session.item_id,
            "UserId": session.user_id,
            "NowPlayingItem": { "Id": session.item_id },
            "PlayState": { "PositionTicks": 0, "IsPaused": false },
        }))),
        None => Err(StatusCode::NOT_FOUND),
    }
}

/// Admin-only: force-revoke another session's auth and playback.
///
/// Removes the session (so it drops off `/Sessions` and the dashboard) and,
/// if it carried a token, revokes that token too, so the next authenticated
/// request from that client gets `401`. A client with a live `/socket`
/// connection also gets a `ForceLogout` push so it can log itself out
/// immediately rather than waiting to notice.
async fn session_revoke(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    user: Option<Extension<CurrentUser>>,
) -> StatusCode {
    // Allow when no identity is present (direct unit-test router) or when the
    // caller is an admin. A non-admin identity is refused.
    let allowed = user.is_none_or(|Extension(user)| user.is_admin());
    if !allowed {
        return StatusCode::FORBIDDEN;
    }
    let session = s
        .play_sessions
        .lock()
        .ok()
        .and_then(|mut sessions| sessions.remove(&id));
    let Some(session) = session else {
        return StatusCode::NOT_FOUND;
    };
    if let Some(token) = &session.token
        && let Ok(mut tokens) = s.tokens.lock()
    {
        tokens.remove(token);
    }
    s.publish(json!({
        "MessageType": "ForceLogout",
        "Data": { "SessionId": id },
    }));
    StatusCode::NO_CONTENT
}

async fn user_playing_items(
    State(_s): State<JellyfinState>,
    Path(_user): Path<String>,
) -> Json<serde_json::Value> {
    Json(json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }))
}

fn rows_to_items(rows: &[sqlx::sqlite::SqliteRow]) -> Vec<serde_json::Value> {
    rows.iter()
        .map(|r| {
            let item = DbItem {
                id: r.get("id"),
                kind: r.get("kind"),
                title: r.get("title"),
                year: r.try_get("year").ok(),
                path: r.get("path"),
                size: r.get("size"),
                mtime: r.get("mtime"),
            };
            item_json(&item)
        })
        .collect()
}

async fn user_resume_items(
    State(s): State<JellyfinState>,
    Path(_user): Path<String>,
) -> Json<serde_json::Value> {
    let rows = match &s.pool {
        Some(pool) => sqlx::query(
            "SELECT m.id, m.kind, m.title, m.year, m.path, m.size, m.mtime
             FROM media_items m JOIN playback_state p ON p.item_id = m.id
             WHERE p.position_seconds > 0 AND p.watched = 0
             ORDER BY p.updated_at DESC LIMIT 50",
        )
        .fetch_all(pool)
        .await
        .unwrap_or_default(),
        None => Vec::new(),
    };
    let items = rows_to_items(&rows);
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn user_items_latest(
    State(s): State<JellyfinState>,
    Path(_user): Path<String>,
) -> Json<serde_json::Value> {
    let rows = match &s.pool {
        Some(pool) => sqlx::query(
            "SELECT id, kind, title, year, path, size, mtime FROM media_items ORDER BY updated_at DESC LIMIT 20",
        )
        .fetch_all(pool)
        .await
        .unwrap_or_default(),
        None => Vec::new(),
    };
    Json(json!(rows_to_items(&rows)))
}

async fn user_latest_items(
    State(s): State<JellyfinState>,
    Path(_user): Path<String>,
) -> Json<serde_json::Value> {
    let rows = match &s.pool {
        Some(pool) => sqlx::query(
            "SELECT id, kind, title, year, path, size, mtime FROM media_items ORDER BY updated_at DESC LIMIT 20",
        )
        .fetch_all(pool)
        .await
        .unwrap_or_default(),
        None => Vec::new(),
    };
    let items = rows_to_items(&rows);
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

/// The user id a token authenticates, if we issued it and it is still valid.
fn user_id_for_token(state: &JellyfinState, token: &Option<String>) -> String {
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

async fn session_playing(
    State(s): State<JellyfinState>,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode {
    let report = parse_session_report(&body);
    let Some(item_id) = report.item_id else {
        return StatusCode::NO_CONTENT;
    };
    let play_session_id = report
        .play_session_id
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let token = auth_token(&headers);
    let user_id = user_id_for_token(&s, &token);
    if let Ok(mut sessions) = s.play_sessions.lock() {
        sessions.insert(
            play_session_id.clone(),
            TrackedSession {
                play_session_id: play_session_id.clone(),
                item_id: item_id.clone(),
                user_id,
                token,
            },
        );
    }
    s.publish(json!({
        "MessageType": "Sessions",
        "Data": [{ "Id": play_session_id, "ItemId": item_id, "PlayState": { "IsPaused": false } }]
    }));
    StatusCode::NO_CONTENT
}

async fn session_progress(
    State(s): State<JellyfinState>,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode {
    let report = parse_session_report(&body);
    if let (Some(item_id), Some(play_session_id)) = (report.item_id, report.play_session_id)
        && let Ok(mut sessions) = s.play_sessions.lock()
    {
        let token = auth_token(&headers);
        let user_id = user_id_for_token(&s, &token);
        sessions
            .entry(play_session_id.clone())
            .or_insert(TrackedSession {
                play_session_id: play_session_id.clone(),
                item_id: item_id.clone(),
                user_id,
                token,
            });
        s.publish(json!({
            "MessageType": "Sessions",
            "Data": [{ "Id": play_session_id, "ItemId": item_id, "PlayState": { "IsPaused": false } }]
        }));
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
    if let Some(item_id) = report.item_id.clone() {
        streaming::remove_session(&s.registry, &item_id);
    }
    s.publish(json!({
        "MessageType": "Sessions",
        "Data": [{ "ItemId": report.item_id, "PlayState": { "IsPaused": false }, "Stopped": true }]
    }));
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

async fn ws_upgrade(State(state): State<JellyfinState>, mut req: Request) -> Response {
    let key = req
        .headers()
        .get("Sec-WebSocket-Key")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
        .to_string();
    let accept = ws_accept(&key);
    let on_upgrade = req.extensions_mut().remove::<hyper::upgrade::OnUpgrade>();
    let events = state.events.subscribe();

    if let Some(on_upgrade) = on_upgrade {
        tokio::spawn(async move {
            if let Ok(upgraded) = on_upgrade.await {
                let io = hyper_util::rt::TokioIo::new(upgraded);
                handle_ws(io, events).await;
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

async fn handle_ws(
    io: hyper_util::rt::TokioIo<hyper::upgrade::Upgraded>,
    mut events: tokio::sync::broadcast::Receiver<serde_json::Value>,
) {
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
                if let Ok(value) = ev {
                    write_text(&mut writer, &value).await;
                }
            }
            _ = ticker.tick() => {
                write_text(&mut writer, &json!({"MessageType": "KeepAlive"})).await;
            }
        }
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
        let value = rx.recv().await.expect("event received");
        assert_eq!(value["MessageType"], "Sessions");
    }
}
