mod audio;
mod sessions;
mod socket;
mod sources;
#[cfg(feature = "syncplay")]
mod syncplay;
use self::audio::preferred_audio_language;
use crate::streaming::{self, DeviceProfile, Mode, TranscodeSession};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{MethodRouter, delete, get, post},
};
use serde::Deserialize;
use serde_json::json;
pub use sessions::TrackedSession;
use sqlx::{Row, SqlitePool};
use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};
use tower_http::cors::CorsLayer;
use uuid::Uuid;

const SERVER_ID_KEY: &str = "onerarrt-server";

/// One `/socket` broadcast. `target` names the session that must receive it (the
/// token, as in `syncplay`); `None` reaches every socket.
#[derive(Clone, Debug)]
pub struct Event {
    pub target: Option<String>,
    pub value: serde_json::Value,
}

#[derive(Clone)]
pub struct JellyfinState {
    pub pool: Option<SqlitePool>,
    pub registry: streaming::Registry,
    pub play_sessions: Arc<Mutex<HashMap<String, TrackedSession>>>,
    pub events: tokio::sync::broadcast::Sender<Event>,
    /// Access tokens issued by `/Users/AuthenticateByName`, mapping each to
    /// the user id it authenticates. Removing an entry revokes that token.
    pub tokens: Arc<Mutex<HashMap<String, String>>>,
}

impl JellyfinState {
    pub fn new(pool: Option<SqlitePool>) -> Self {
        Self {
            pool,
            registry: streaming::new_registry(),
            play_sessions: sessions::new_play_sessions(),
            events: tokio::sync::broadcast::channel(64).0,
            tokens: sessions::new_tokens(),
        }
    }

    pub fn with_events(
        pool: Option<SqlitePool>,
        events: tokio::sync::broadcast::Sender<Event>,
    ) -> Self {
        Self {
            pool,
            registry: streaming::new_registry(),
            play_sessions: sessions::new_play_sessions(),
            events,
            tokens: sessions::new_tokens(),
        }
    }

    pub(crate) fn publish(&self, event: serde_json::Value) {
        self.publish_to(None, event);
    }

    /// Send `event` to one session only, or to every socket when `target` is `None`.
    pub(crate) fn publish_to(&self, target: Option<&str>, event: serde_json::Value) {
        let _ = self.events.send(Event {
            target: target.map(str::to_string),
            value: event,
        });
    }
}

pub fn router() -> Router {
    router_with_state(JellyfinState::new(None))
}

/// Registers a Jellyfin route under its declared casing and all lowercase, so
/// clients that send `/users/public` match `/Users/Public` as on Jellyfin.
trait CaseInsensitiveRoutes {
    fn route_ci(self, path: &str, method: MethodRouter<JellyfinState>) -> Self;
}

impl CaseInsensitiveRoutes for Router<JellyfinState> {
    fn route_ci(self, path: &str, method: MethodRouter<JellyfinState>) -> Self {
        let mut aliases = vec![path.to_string()];
        let lower = path.to_ascii_lowercase();
        if lower != path {
            aliases.push(lower);
        }
        // Jellyfin Web's API client keeps the first segment's casing and
        // lowercases the rest, as in `/Users/authenticatebyname`.
        if let Some((first, rest)) = path.trim_start_matches('/').split_once('/') {
            let mixed = format!("/{first}/{}", rest.to_ascii_lowercase());
            if !aliases.contains(&mixed) {
                aliases.push(mixed);
            }
        }
        let mut router = self;
        for alias in aliases {
            router = router.route(&alias, method.clone());
        }
        router
    }
}

pub fn router_with_pool(pool: SqlitePool) -> Router {
    router_with_state(JellyfinState::new(Some(pool)))
}

/// Build the router with an external event bus for WebSocket broadcasts.
pub fn router_with_pool_events(
    pool: SqlitePool,
    events: tokio::sync::broadcast::Sender<Event>,
) -> Router {
    router_with_state(JellyfinState::with_events(Some(pool), events))
}

pub fn router_with_state(state: JellyfinState) -> Router {
    let guard_state = state.clone();
    let router = Router::new()
        .route_ci("/System/Info", get(system_info))
        .route_ci("/System/Ping", get(system_ping))
        .route_ci("/System/Endpoint", get(system_endpoint))
        .route_ci("/System/Info/Public", get(system_info_public))
        .route_ci("/Playback/BitrateTest", get(bitrate_test))
        .route_ci("/QuickConnect/Enabled", get(quick_connect_enabled))
        .route_ci("/Users/AuthenticateByName", post(auth_by_name))
        .route_ci("/Users/Me", get(users_me))
        .route_ci("/Users/Public", get(users_public))
        .route_ci(
            "/DisplayPreferences/{id}",
            get(display_preferences).post(update_display_preferences),
        )
        .route_ci("/Users", get(users_list))
        .route_ci("/Users/{id}", get(users_get))
        .route_ci("/Users/{id}/Policy", get(user_policy).post(set_user_policy))
        .route_ci("/System/Configuration", get(system_configuration))
        .route_ci("/Branding/Configuration", get(branding_configuration))
        .route_ci("/Items", get(items_list))
        .route_ci("/Items/Latest", get(items_latest))
        .route_ci("/Items/Counts", get(items_counts))
        .route_ci("/Items/{id}", get(item_by_id))
        .route_ci("/Items/{id}/Download", get(item_download))
        .route_ci("/Items/{id}/Similar", get(similar_items))
        .route_ci("/Items/{id}/Images", get(item_images))
        .route_ci("/Items/{id}/MediaSources", get(item_media_sources))
        .route_ci("/Persons/{id}/Items", get(person_items))
        .route_ci("/Items/{id}/LocalTrailers", get(local_trailers))
        .route_ci("/Items/{id}/ThemeMedia", get(theme_media))
        .route_ci("/Shows/Upcoming", get(shows_upcoming))
        .route_ci("/Playlists", get(playlists_list).post(create_playlist))
        .route_ci("/Playlists/{id}", get(playlist_get).delete(playlist_delete))
        .route_ci("/Playlists/{id}/Items", get(playlist_items))
        .route_ci("/Collections", get(collections_list))
        .route_ci("/Collections/{id}/Items", get(collection_items_list))
        .route_ci("/Items/{id}/Chapters", get(chapters_list))
        .route_ci(
            "/Items/{id}/Trickplay/{width}/{index}",
            get(trickplay_image),
        )
        .route_ci(
            "/Videos/{id}/Trickplay/{width}/{index}",
            get(trickplay_image),
        )
        .route_ci(
            "/Items/{id}/UserData",
            get(user_data_get).post(user_data_post),
        )
        .route_ci("/Items/{id}/Images/{image_type}", get(item_image))
        .route_ci(
            "/Items/{id}/Images/{image_type}/{index}",
            get(item_image_indexed),
        )
        .route_ci(
            "/Items/{id}/PlaybackInfo",
            get(playback_info).post(playback_info),
        )
        .route_ci("/Shows/{id}/Seasons", get(show_seasons))
        .route_ci("/Shows/{id}/Episodes", get(show_episodes))
        .route_ci("/Shows/NextUp", get(shows_next_up))
        .route_ci("/Genres", get(genres_list))
        .route_ci("/Persons", get(persons_list))
        .route_ci("/Persons/{name}", get(person_by_name))
        .route_ci("/Library/MediaFolders", get(media_folders))
        .route_ci("/UserViews", get(media_folders))
        .route_ci("/Users/{id}/Views", get(media_folders))
        .route_ci("/Users/{id}/Items", get(user_items))
        .route_ci("/Users/{user}/Items/{item}", get(user_item_by_id))
        .route_ci("/Users/{id}/Items/Latest", get(user_items_latest))
        .route_ci("/Users/{id}/Items/Resume", get(user_resume_items))
        .route_ci("/UserItems/Resume", get(user_resume_all))
        .route_ci(
            "/UserItems/{id}/UserData",
            get(user_data_get).post(user_data_post),
        )
        .route_ci("/Sessions/Capabilities/Full", post(session_capabilities))
        .route_ci("/Studios", get(studios_list))
        .route_ci("/Studios/{name}", get(studio_by_name))
        .route_ci("/Genres/{name}", get(genre_by_name))
        .route_ci("/Genres/{id}/Items", get(genre_items))
        .route_ci("/Users/{id}/FavoriteItems", get(favorite_items))
        .route_ci("/Videos/{id}/stream", get(video_stream))
        .route_ci("/Videos/{id}/master.m3u8", get(video_master))
        .route_ci("/Videos/{id}/{segment}", get(video_segment))
        .route_ci("/Audio/{id}/stream", get(audio_stream))
        .route_ci("/Sessions", get(sessions_list))
        .route_ci(
            "/Sessions/{id}",
            get(session_detail).delete(sessions::session_revoke),
        )
        // Alias under the onerarrt REST namespace for admin tooling that
        // otherwise talks to `/api/v1`, not the Jellyfin-compat surface.
        .route_ci("/api/v1/sessions/{id}", delete(sessions::session_revoke))
        .route_ci("/api/v1/sessions", get(sessions::sessions_api))
        .route_ci("/Sessions/{id}/Ping", post(session_ping))
        .route_ci("/Sessions/Logout", post(session_logout))
        .route_ci("/Users/{id}/PlayingItems", get(user_playing_items))
        .route_ci("/Users/{id}/ResumeItems", get(user_resume_items))
        .route_ci("/Users/{id}/Latest", get(user_latest_items))
        .route_ci("/Sessions/Playing", post(session_playing))
        .route_ci("/Sessions/Playing/Progress", post(session_progress))
        .route_ci("/Sessions/Playing/Stopped", post(session_stopped))
        .route_ci("/Sessions/Progress", post(session_progress))
        .route_ci("/Sessions/Stopped", post(session_stopped))
        .route_ci("/socket", get(socket::ws_upgrade));
    #[cfg(feature = "syncplay")]
    let router = router.merge(syncplay::router());
    router
        .with_state(state)
        .layer(middleware::from_fn_with_state(
            guard_state,
            sessions::token_guard,
        ))
        // Jellyfin clients load web UI from their own origin, so the API answers
        // preflights and reflects the caller's origin, as Jellyfin itself does.
        .layer(CorsLayer::very_permissive())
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

async fn system_ping() -> Json<&'static str> {
    Json("pong")
}

async fn system_endpoint() -> Json<serde_json::Value> {
    Json(json!({ "IsInNetwork": true, "IsLocal": false }))
}

#[derive(Deserialize, Default)]
struct BitrateQuery {
    #[serde(rename = "Size", alias = "size")]
    size: Option<usize>,
}

async fn bitrate_test(Query(q): Query<BitrateQuery>) -> Response {
    let size = q.size.unwrap_or(500_000).min(4_000_000);
    let mut response = Response::new(axum::body::Body::from(vec![0u8; size]));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        "application/octet-stream".parse().unwrap(),
    );
    response
}

async fn quick_connect_enabled() -> Json<bool> {
    Json(false)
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
    let server_name = crate::config::branding::server_name(s.pool.as_ref()).await;
    Json(json!({
        "ServerName": server_name,
        "Version": server_version(),
        "Id": server_id(),
    }))
}

async fn system_info_public(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let server_name = crate::config::branding::server_name(s.pool.as_ref()).await;
    Json(json!({
        "ServerName": server_name,
        "Version": server_version(),
        "Id": server_id(),
        "StartupWizardCompleted": true,
    }))
}

const AUTHENTICATION_PROVIDER_ID: &str =
    "Jellyfin.Server.Implementations.Users.DefaultAuthenticationProvider";
const PASSWORD_RESET_PROVIDER_ID: &str =
    "Jellyfin.Server.Implementations.Users.DefaultPasswordResetProvider";

fn user_configuration() -> serde_json::Value {
    json!({
        "AudioLanguagePreference": null,
        "PlayDefaultAudioTrack": true,
        "SubtitleLanguagePreference": null,
        "DisplayMissingEpisodes": false,
        "GroupedFolders": [],
        "SubtitleMode": "Default",
        "DisplayCollectionsView": false,
        "EnableLocalPassword": false,
        "OrderedViews": [],
        "LatestItemsExcludes": [],
        "MyMediaExcludes": [],
        "HidePlayedInLatest": true,
        "RememberAudioSelections": true,
        "RememberSubtitleSelections": true,
        "EnableNextEpisodeAutoPlay": true,
        "CastReceiverId": null,
    })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "PascalCase")]
struct UserPolicy {
    is_administrator: bool,
    is_hidden: bool,
    enable_collection_management: bool,
    enable_subtitle_management: bool,
    enable_lyric_management: bool,
    is_disabled: bool,
    max_parental_rating: Option<i32>,
    max_parental_sub_rating: Option<i32>,
    blocked_tags: Vec<String>,
    allowed_tags: Vec<String>,
    enable_user_preference_access: bool,
    access_schedules: Vec<serde_json::Value>,
    block_unrated_items: Vec<String>,
    enable_remote_control_of_other_users: bool,
    enable_shared_device_control: bool,
    enable_remote_access: bool,
    enable_live_tv_management: bool,
    enable_live_tv_access: bool,
    enable_media_playback: bool,
    enable_audio_playback_transcoding: bool,
    enable_video_playback_transcoding: bool,
    enable_playback_remuxing: bool,
    force_remote_source_transcoding: bool,
    enable_content_deletion: bool,
    enable_content_deletion_from_folders: Vec<String>,
    enable_content_downloading: bool,
    enable_sync_transcoding: bool,
    enable_media_conversion: bool,
    enabled_devices: Vec<String>,
    enable_all_devices: bool,
    enabled_channels: Vec<String>,
    enable_all_channels: bool,
    enabled_folders: Vec<String>,
    enable_all_folders: bool,
    invalid_login_attempt_count: i32,
    login_attempts_before_lockout: i32,
    max_active_sessions: i32,
    enable_public_sharing: bool,
    blocked_media_folders: Vec<String>,
    blocked_channels: Vec<String>,
    remote_client_bitrate_limit: i32,
    authentication_provider_id: &'static str,
    password_reset_provider_id: &'static str,
    sync_play_access: &'static str,
}

fn user_policy_json(is_admin: bool) -> serde_json::Value {
    serde_json::to_value(UserPolicy {
        is_administrator: is_admin,
        is_hidden: false,
        enable_collection_management: is_admin,
        enable_subtitle_management: is_admin,
        enable_lyric_management: is_admin,
        is_disabled: false,
        max_parental_rating: None,
        max_parental_sub_rating: None,
        blocked_tags: Vec::new(),
        allowed_tags: Vec::new(),
        enable_user_preference_access: true,
        access_schedules: Vec::new(),
        block_unrated_items: Vec::new(),
        enable_remote_control_of_other_users: is_admin,
        enable_shared_device_control: false,
        enable_remote_access: true,
        enable_live_tv_management: false,
        enable_live_tv_access: false,
        enable_media_playback: true,
        enable_audio_playback_transcoding: true,
        enable_video_playback_transcoding: true,
        enable_playback_remuxing: true,
        force_remote_source_transcoding: false,
        enable_content_deletion: is_admin,
        enable_content_deletion_from_folders: Vec::new(),
        enable_content_downloading: true,
        enable_sync_transcoding: true,
        enable_media_conversion: false,
        enabled_devices: Vec::new(),
        enable_all_devices: true,
        enabled_channels: Vec::new(),
        enable_all_channels: true,
        enabled_folders: Vec::new(),
        enable_all_folders: true,
        invalid_login_attempt_count: 0,
        login_attempts_before_lockout: -1,
        max_active_sessions: 0,
        enable_public_sharing: true,
        blocked_media_folders: Vec::new(),
        blocked_channels: Vec::new(),
        remote_client_bitrate_limit: 0,
        authentication_provider_id: AUTHENTICATION_PROVIDER_ID,
        password_reset_provider_id: PASSWORD_RESET_PROVIDER_ID,
        sync_play_access: "CreateAndJoinGroups",
    })
    .unwrap_or(serde_json::Value::Null)
}

async fn policy_for(pool: Option<&SqlitePool>, id: &str, is_admin: bool) -> serde_json::Value {
    let mut policy = user_policy_json(is_admin);
    if let Some(pool) = pool
        && let Ok(Some(raw)) = sqlx::query_scalar::<_, String>(
            "SELECT policy_json FROM user_policies WHERE user_id = ?",
        )
        .bind(id)
        .fetch_optional(pool)
        .await
        && let Ok(stored) = serde_json::from_str::<serde_json::Value>(&raw)
        && let (Some(target), Some(source)) = (policy.as_object_mut(), stored.as_object())
    {
        for (key, value) in source {
            target.insert(key.clone(), value.clone());
        }
    }
    policy
}

async fn user_json(
    pool: Option<&SqlitePool>,
    id: &str,
    name: &str,
    is_admin: bool,
) -> serde_json::Value {
    json!({
        "Name": name,
        "ServerId": server_id(),
        "Id": id,
        "HasPassword": false,
        "HasConfiguredPassword": false,
        "HasConfiguredEasyPassword": false,
        "EnableAutoLogin": false,
        "Configuration": user_configuration(),
        "Policy": policy_for(pool, id, is_admin).await,
    })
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
    // SyncPlay and the session list report user names, so the login name has to
    // resolve. Jellyfin clients derive the id from the name, so record the pair.
    if let Some(pool) = &s.pool {
        let _ = sqlx::query(
            "INSERT INTO users (id, name, role, auth_source) VALUES (?, ?, 'user', 'jellyfin') \
             ON CONFLICT DO NOTHING",
        )
        .bind(&uid)
        .bind(&req.username)
        .execute(pool)
        .await;
    }
    let token = sessions::issue_token(&s, &uid);
    let user = user_json(
        s.pool.as_ref(),
        &uid,
        &req.username,
        uid == user_id("admin"),
    )
    .await;
    tracing::info!(user = %req.username, "Jellyfin login succeeded");
    Ok(Json(json!({
        "User": user,
        "AccessToken": token,
        "ServerId": server_id(),
    })))
}

async fn users_me(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let id = user_id("admin");
    Json(user_json(s.pool.as_ref(), &id, "admin", true).await)
}

async fn users_public(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let id = user_id("admin");
    Json(json!(
        [user_json(s.pool.as_ref(), &id, "admin", true).await]
    ))
}

async fn users_list(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let id = user_id("admin");
    Json(json!(
        [user_json(s.pool.as_ref(), &id, "admin", true).await]
    ))
}

async fn display_preferences(
    Path(id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Json<serde_json::Value> {
    let client = query.get("client").cloned().unwrap_or_default();
    Json(json!({
        "Id": id,
        "ViewType": null,
        "SortBy": "SortName",
        "IndexBy": "SortName",
        "RememberIndexing": false,
        "PrimaryImageHeight": 250,
        "PrimaryImageWidth": 250,
        "CustomPrefs": {},
        "ScrollDirection": "Horizontal",
        "ShowBackdrop": true,
        "RememberSorting": false,
        "SortOrder": "Ascending",
        "ShowSidebar": true,
        "Client": client,
    }))
}

async fn update_display_preferences() -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn users_get(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let admin = id == user_id("admin");
    let mut name = if admin {
        "admin".to_string()
    } else {
        id.clone()
    };
    if let Some(pool) = &s.pool
        && let Ok(Some(db_name)) =
            sqlx::query_scalar::<_, String>("SELECT name FROM users WHERE id = ?")
                .bind(&id)
                .fetch_optional(pool)
                .await
    {
        name = db_name;
    }
    Json(user_json(s.pool.as_ref(), &id, &name, admin || name == "admin").await)
}

async fn user_policy(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let is_admin = id == user_id("admin");
    Json(policy_for(s.pool.as_ref(), &id, is_admin).await)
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

async fn session_logout(State(s): State<JellyfinState>, headers: HeaderMap) -> StatusCode {
    #[cfg(feature = "syncplay")]
    if let Some(token) = sessions::auth_token(&headers) {
        syncplay::drop_session(&s, &token).await;
    }
    #[cfg(not(feature = "syncplay"))]
    let _ = (&s, &headers);
    StatusCode::NO_CONTENT
}

async fn system_configuration(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let server_name = crate::config::branding::server_name(s.pool.as_ref()).await;
    Json(json!({
        "ServerName": server_name,
        "UICulture": "en-US",
        "QuickConnectAvailable": false,
        "EnableCaseSensitiveItemIds": false,
    }))
}

/// Jellyfin's login-screen branding, matching `BrandingOptionsDto`.
async fn branding_configuration(State(s): State<JellyfinState>) -> Json<serde_json::Value> {
    let branding = crate::config::branding::load(s.pool.as_ref()).await;
    Json(json!({
        "LoginDisclaimer": branding.login_disclaimer.unwrap_or_default(),
        "CustomCss": "",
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
    #[sqlx(default)]
    metadata_json: Option<String>,
}

/// The title to show the viewer: their language when the item carries a
/// translation, the stored title otherwise.
fn display_name(it: &DbItem, language: &str) -> String {
    it.metadata_json
        .as_deref()
        .and_then(|meta| crate::domain::languages::localized_title(meta, language))
        .unwrap_or_else(|| it.title.clone())
}

async fn load_items(pool: &Option<SqlitePool>) -> Vec<DbItem> {
    let Some(pool) = pool else {
        return vec![];
    };
    sqlx::query_as::<_, DbItem>(
        "SELECT id, kind, title, year, path, size, mtime, metadata_json FROM media_items",
    )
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

fn item_metadata(it: &DbItem) -> serde_json::Value {
    it.metadata_json
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn item_image_url(it: &DbItem, kind: &str) -> Option<String> {
    let key = if kind.eq_ignore_ascii_case("Primary") {
        "poster_url"
    } else if kind.eq_ignore_ascii_case("Backdrop") {
        "backdrop_url"
    } else {
        return None;
    };
    item_metadata(it)
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

fn meta_id(meta: &serde_json::Value, key: &str) -> Option<String> {
    match meta.get(key)? {
        serde_json::Value::String(value) => Some(value.clone()),
        serde_json::Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn provider_ids(meta: &serde_json::Value) -> serde_json::Value {
    let mut ids = serde_json::Map::new();
    for (key, provider) in [("tmdb_id", "Tmdb"), ("tvdb_id", "Tvdb")] {
        if let Some(id) = meta_id(meta, key) {
            ids.insert(provider.to_string(), serde_json::Value::String(id));
        }
    }
    serde_json::Value::Object(ids)
}

fn empty_user_data(id: &str) -> serde_json::Value {
    json!({
        "Key": id,
        "ItemId": id,
        "Played": false,
        "PlaybackPositionTicks": 0,
        "PlayCount": 0,
        "IsFavorite": false,
    })
}

fn item_json(it: &DbItem, language: &str) -> serde_json::Value {
    let meta = item_metadata(it);
    let item_type = jf_type(&it.kind);
    let is_series = item_type == "Series";
    let is_movie = item_type == "Movie";
    let container = container_of(&it.path);
    let lower_path = it.path.to_ascii_lowercase();
    let is_hd = ["1080p", "720p", "2160p", "4k", "x265", "hevc"]
        .iter()
        .any(|marker| lower_path.contains(marker));
    let mut value = json!({
        "Id": it.id,
        "Name": display_name(it, language),
        "Type": item_type,
        "MediaType": media_type(&it.kind),
        "RunTimeTicks": 0,
        "ProductionYear": it.year,
        "Path": it.path,
        "DateCreated": it.mtime,
        "ImageTags": {},
        "BackdropImageTags": [],
        "ParentId": null,
        "UserData": empty_user_data(&it.id),
        "Genres": [],
        "GenreItems": [],
        "Studios": [],
        "People": [],
        "ProviderIds": provider_ids(&meta),
        "Taglines": [],
        "Tags": [],
        "LocationType": "FileSystem",
        "ProductionLocations": [],
        "RemoteTrailers": [],
        "MediaSources": [],
        "MediaStreams": [],
        "SpecialFeatureCount": 0,
        "LocalTrailerCount": 0,
        "TrailerCount": 0,
        "PlayAccess": "Full",
        "CanDelete": false,
        "CanDownload": true,
        "IsFolder": is_series,
        "IsMovie": is_movie,
        "IsSeries": is_series,
        "IsHD": is_hd,
        "Etag": format!("{}-{}", it.id, it.mtime),
        "ServerId": server_id(),
        "Container": container,
        "SortName": it.title.clone(),
        "ImageBlurHashes": {},
        "MediaSourceCount": 1,
        "PartCount": 1,
    });
    if let Some(overview) = meta.get("overview").and_then(serde_json::Value::as_str)
        && !overview.is_empty()
    {
        value["Overview"] = json!(overview);
    }
    if item_image_url(it, "Primary").is_some() {
        value["ImageTags"] = json!({ "Primary": "primary" });
        value["PrimaryImageAspectRatio"] = json!(2.0 / 3.0);
    }
    if item_image_url(it, "Backdrop").is_some() {
        value["BackdropImageTags"] = json!(["backdrop"]);
    }
    value
}

#[derive(Deserialize, Default)]
struct ItemsQuery {
    #[serde(rename = "ParentId")]
    parent_id: Option<String>,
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
    headers: axum::http::HeaderMap,
    Query(q): Query<ItemsQuery>,
) -> Json<serde_json::Value> {
    items_response(&s, &headers, q).await
}

async fn user_items(
    State(s): State<JellyfinState>,
    headers: axum::http::HeaderMap,
    Path(_user): Path<String>,
    Query(q): Query<ItemsQuery>,
) -> Json<serde_json::Value> {
    items_response(&s, &headers, q).await
}

async fn items_response(
    s: &JellyfinState,
    headers: &axum::http::HeaderMap,
    q: ItemsQuery,
) -> Json<serde_json::Value> {
    let language = audio::display_language(s, headers).await;
    let mut items = load_items(&s.pool).await;
    if let Some(parent) = q.parent_id.as_deref() {
        let parent = parent.to_ascii_lowercase();
        match parent.as_str() {
            "movie" | "movies" => items.retain(|it| it.kind == "Movie"),
            "series" | "tvshows" => items.retain(|it| it.kind == "Series"),
            "anime" => items.retain(|it| it.kind == "Anime"),
            _ => {}
        }
    }
    // filter by include types
    if let Some(types) = &q.include_item_types {
        let wanted: Vec<String> = types.split(',').map(|x| x.trim().to_lowercase()).collect();
        items.retain(|it| {
            wanted.contains(&jf_type(&it.kind).to_lowercase())
                || wanted.contains(&it.kind.to_lowercase())
        });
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
    let arr: Vec<serde_json::Value> = slice
        .iter()
        .map(|item| item_json(item, &language))
        .collect();
    Json(json!({
        "Items": arr,
        "TotalRecordCount": total,
        "StartIndex": start,
    }))
}

async fn items_latest(
    State(s): State<JellyfinState>,
    headers: axum::http::HeaderMap,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Json<serde_json::Value> {
    let language = audio::display_language(&s, &headers).await;
    let limit = q
        .get("Limit")
        .or_else(|| q.get("limit"))
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(20);
    let rows = match &s.pool {
        Some(pool) => sqlx::query(
            "SELECT id, kind, title, year, path, size, mtime, metadata_json FROM media_items ORDER BY updated_at DESC LIMIT ?",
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
                metadata_json: r.try_get("metadata_json").ok().flatten(),
            };
            item_json(&item, &language)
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
        "SongCount": music,
        "ItemCount": movie + series + episode + music,
    }))
}

async fn local_trailers(
    State(_s): State<JellyfinState>,
    Path(_id): Path<String>,
) -> Json<serde_json::Value> {
    Json(json!([]))
}

async fn theme_media(
    State(_s): State<JellyfinState>,
    Path(_id): Path<String>,
) -> Json<serde_json::Value> {
    Json(json!({
        "ThemeVideosResult": { "Items": [], "TotalRecordCount": 0, "StartIndex": 0 },
        "ThemeSongsResult": { "Items": [], "TotalRecordCount": 0, "StartIndex": 0 },
        "SoundtrackSongsResult": { "Items": [], "TotalRecordCount": 0, "StartIndex": 0 },
    }))
}

async fn shows_upcoming(State(_s): State<JellyfinState>) -> Json<serde_json::Value> {
    Json(json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }))
}

async fn item_by_id(
    State(s): State<JellyfinState>,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    item_response(&s, &headers, &id).await
}

async fn user_item_by_id(
    State(s): State<JellyfinState>,
    headers: axum::http::HeaderMap,
    Path((_user, id)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    item_response(&s, &headers, &id).await
}

async fn item_response(
    s: &JellyfinState,
    headers: &axum::http::HeaderMap,
    id: &str,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let language = audio::display_language(s, headers).await;
    let items = load_items(&s.pool).await;
    if let Some(it) = items.into_iter().find(|x| x.id == id) {
        return Ok(Json(item_json(&it, &language)));
    }
    if let Some(pool) = &s.pool
        && let Ok(Some(row)) = sqlx::query(
            "SELECT id, series_id, season, episode, title, path FROM episodes WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(pool)
        .await
    {
        let episode_id: String = row.get("id");
        let series_id: String = row.get("series_id");
        let season: i64 = row.get("season");
        let episode: i64 = row.get("episode");
        let title: String = row.get("title");
        let path: String = row.get("path");
        return Ok(Json(episode_json(
            &series_id,
            &episode_id,
            season,
            episode,
            &title,
            &path,
        )));
    }
    Err(StatusCode::NOT_FOUND)
}

async fn find_playable_item(pool: &Option<SqlitePool>, id: &str) -> Option<DbItem> {
    let items = load_items(pool).await;
    if let Some(item) = items.into_iter().find(|item| item.id == id) {
        return Some(item);
    }
    let pool = pool.as_ref()?;
    let row = sqlx::query("SELECT id, title, path FROM episodes WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()?;
    let path: String = row.get("path");
    let meta = std::fs::metadata(&path).ok();
    let size = meta.as_ref().map(|meta| meta.len() as i64).unwrap_or(0);
    let mtime = meta
        .and_then(|meta| meta.modified().ok())
        .map(chrono::DateTime::<chrono::Utc>::from)
        .map(|date| date.to_rfc3339())
        .unwrap_or_default();
    Some(DbItem {
        id: id.to_string(),
        kind: "Episode".to_string(),
        title: row.get("title"),
        year: None,
        path,
        size,
        mtime,
        metadata_json: None,
    })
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
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let language = audio::display_language(&s, &headers).await;
    let items = load_items(&s.pool).await;
    let Some(target) = items.iter().find(|x| x.id == id) else {
        return Json(json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }));
    };
    let similar: Vec<serde_json::Value> = items
        .iter()
        .filter(|x| x.id != id && x.kind.eq_ignore_ascii_case(&target.kind))
        .take(24)
        .map(|item| item_json(item, &language))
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
    headers: HeaderMap,
) -> Json<serde_json::Value> {
    let items = load_items(&s.pool).await;
    match items.iter().find(|x| x.id == id) {
        Some(item) => {
            let preferred = preferred_audio_language(&s, &headers).await;
            let files = sources::files(s.pool.as_ref(), item).await;
            let infos = tokio::task::spawn_blocking(move || sources::streams(files, &preferred))
                .await
                .unwrap_or_default();
            let list: Vec<serde_json::Value> = infos
                .iter()
                .map(|info| sources::json(item, info, true, ""))
                .collect();
            Json(json!(list))
        }
        None => Json(json!([])),
    }
}

async fn person_items(
    State(s): State<JellyfinState>,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let language = audio::display_language(&s, &headers).await;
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
                    "SELECT m.id, m.kind, m.title, m.year, m.path, m.size, m.mtime, m.metadata_json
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
    let items = rows_to_items(&rows, &language);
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
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let language = audio::display_language(&s, &headers).await;
    let rows = match &s.pool {
        Some(pool) => sqlx::query(
            "SELECT m.id, m.kind, m.title, m.year, m.path, m.size, m.mtime, m.metadata_json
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
                metadata_json: r.try_get("metadata_json").ok().flatten(),
            };
            item_json(&item, &language)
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
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let language = audio::display_language(&s, &headers).await;
    let numeric = id.trim_start_matches("collection-").parse::<i64>().ok();
    let rows = match (&s.pool, numeric) {
        (Some(pool), Some(collection_id)) => sqlx::query(
            "SELECT m.id, m.kind, m.title, m.year, m.path, m.size, m.mtime, m.metadata_json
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
                metadata_json: r.try_get("metadata_json").ok().flatten(),
            };
            item_json(&item, &language)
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
            let season_id = format!("{id}-s{season}");
            let name = format!("Season {season}");
            json!({
                "Id": season_id,
                "Name": name,
                "Type": "Season",
                "IndexNumber": season,
                "SeriesId": id,
                "ServerId": server_id(),
                "IsFolder": true,
                "IsMovie": false,
                "IsSeries": false,
                "IsHD": false,
                "ImageTags": {},
                "BackdropImageTags": [],
                "UserData": empty_user_data(&season_id),
                "Genres": [],
                "GenreItems": [],
                "Studios": [],
                "People": [],
                "ProviderIds": {},
                "Taglines": [],
                "Tags": [],
                "LocationType": "FileSystem",
                "MediaSources": [],
                "MediaStreams": [],
                "PlayAccess": "Full",
                "CanDelete": false,
                "CanDownload": false,
                "Etag": season_id,
                "SortName": name,
                "ImageBlurHashes": {},
            })
        })
        .collect();
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

fn episode_json(
    series_id: &str,
    episode_id: &str,
    season: i64,
    episode: i64,
    title: &str,
    path: &str,
) -> serde_json::Value {
    json!({
        "Id": episode_id,
        "Name": title,
        "Type": "Episode",
        "IndexNumber": episode,
        "ParentIndexNumber": season,
        "SeriesId": series_id,
        "SeasonId": format!("{series_id}-s{season}"),
        "SeasonName": format!("Season {season}"),
        "Path": path,
        "MediaType": "Video",
        "ServerId": server_id(),
        "RunTimeTicks": 0,
        "IsFolder": false,
        "IsMovie": false,
        "IsSeries": false,
        "IsHD": false,
        "ImageTags": {},
        "BackdropImageTags": [],
        "UserData": empty_user_data(episode_id),
        "Genres": [],
        "GenreItems": [],
        "Studios": [],
        "People": [],
        "ProviderIds": {},
        "Taglines": [],
        "Tags": [],
        "LocationType": "FileSystem",
        "MediaSources": [],
        "MediaStreams": [],
        "PlayAccess": "Full",
        "CanDelete": false,
        "CanDownload": true,
        "Etag": episode_id,
        "SortName": title,
        "ImageBlurHashes": {},
        "MediaSourceCount": 1,
        "PartCount": 1,
    })
}

async fn show_episodes(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    q: Query<std::collections::HashMap<String, String>>,
) -> Json<serde_json::Value> {
    let season_filter: Option<i64> = q.get("season").and_then(|value| value.parse().ok());
    let season_id_filter: Option<i64> = q
        .get("seasonId")
        .or_else(|| q.get("SeasonId"))
        .and_then(|value| value.rsplit("-s").next())
        .and_then(|value| value.parse().ok());
    let season_filter = season_filter.or(season_id_filter);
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
            episode_json(&id, &episode_id, season, episode, &title, &path)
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
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
) -> Json<serde_json::Value> {
    let language = audio::display_language(&s, &headers).await;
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
                    "SELECT m.id, m.kind, m.title, m.year, m.path, m.size, m.mtime, m.metadata_json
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
    let items = rows_to_items(&rows, &language);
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
            let id = kind.to_ascii_lowercase();
            json!({
                "Id": id,
                "Name": kind,
                "Type": "CollectionFolder",
                "CollectionType": collection,
                "IsFolder": true,
                "ImageTags": {},
                "BackdropImageTags": [],
                "UserData": empty_user_data(&id),
                "Genres": [],
                "Studios": [],
                "People": [],
                "ProviderIds": {},
                "MediaSources": [],
                "MediaStreams": [],
                "PlayAccess": "Full",
                "CanDelete": false,
                "CanDownload": false,
                "ServerId": server_id(),
            })
        })
        .collect();
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn item_image(
    State(s): State<JellyfinState>,
    Path((id, image_type)): Path<(String, String)>,
) -> Response {
    item_image_response(&s, &id, &image_type).await
}

async fn item_image_indexed(
    State(s): State<JellyfinState>,
    Path((id, image_type, _index)): Path<(String, String, String)>,
) -> Response {
    item_image_response(&s, &id, &image_type).await
}

async fn item_image_response(s: &JellyfinState, id: &str, image_type: &str) -> Response {
    let items = load_items(&s.pool).await;
    let Some(item) = items.iter().find(|item| item.id == id) else {
        return png_response();
    };
    let Some(url) = item_image_url(item, image_type) else {
        return png_response();
    };
    match crate::api::library::fetch_image(&url).await {
        Ok(response) => response,
        Err(_) => png_response(),
    }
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

#[derive(Deserialize, Default)]
struct PlaybackInfoRequest {
    #[serde(rename = "DeviceProfile", default)]
    device_profile: Option<DeviceProfile>,
}

async fn playback_info(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let it = find_playable_item(&s.pool, &id)
        .await
        .ok_or(StatusCode::NOT_FOUND)?;

    let req: PlaybackInfoRequest = if body.is_empty() {
        PlaybackInfoRequest::default()
    } else {
        serde_json::from_slice(&body).unwrap_or_default()
    };

    let psid = play_session_id(&id);
    let preferred = preferred_audio_language(&s, &headers).await;
    let files = sources::files(s.pool.as_ref(), &it).await;
    let infos = tokio::task::spawn_blocking(move || sources::streams(files, &preferred))
        .await
        .unwrap_or_default();
    let list: Vec<serde_json::Value> = infos
        .iter()
        .map(|info| {
            let path = info.path.to_string_lossy().to_string();
            let mode = streaming::decide_with_profile(
                &container_of(&path),
                video_codec_of(&path),
                audio_codec_of(&path),
                req.device_profile.as_ref(),
            );
            sources::json(&it, info, mode == Mode::Direct, &psid)
        })
        .collect();
    Ok(Json(json!({
        "MediaSources": list,
        "PlaySessionId": psid,
    })))
}

async fn video_stream(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let source = media_source_param(&q);
    stream_file(&s.pool, &id, &headers, source).await
}

async fn audio_stream(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let source = media_source_param(&q);
    stream_file(&s.pool, &id, &headers, source).await
}

/// Clients spell this parameter both ways.
fn media_source_param(query: &HashMap<String, String>) -> Option<&str> {
    query
        .get("MediaSourceId")
        .or_else(|| query.get("mediaSourceId"))
        .map(String::as_str)
}

async fn stream_file(
    pool: &Option<SqlitePool>,
    id: &str,
    headers: &HeaderMap,
    media_source: Option<&str>,
) -> Response {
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
    match find_playable_item(pool, id).await {
        Some(item) => {
            let path = sources::resolve(pool.as_ref(), &item, media_source).await;
            streaming::serve_file(&path, range.as_deref()).await
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn header_range(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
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

async fn video_master(
    State(s): State<JellyfinState>,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let Some(item) = find_playable_item(&s.pool, &id).await else {
        return synthetic_playlist(&id);
    };
    let path = sources::resolve(s.pool.as_ref(), &item, media_source_param(&q)).await;
    if !path.exists() {
        return synthetic_playlist(&id);
    }

    let mut chosen = item.clone();
    chosen.path = path.to_string_lossy().to_string();
    ensure_transcode_session(&s, &chosen);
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
    Query(q): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    if let Some(container) = segment.strip_prefix("stream.") {
        let path = match find_playable_item(&s.pool, &id).await {
            Some(item) => sources::resolve(s.pool.as_ref(), &item, media_source_param(&q)).await,
            None => std::path::PathBuf::from(format!("/missing/{id}.{container}")),
        };
        return streaming::serve_file(&path, header_range(&headers).as_deref()).await;
    }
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
    let range = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    streaming::serve_file(&segment_path, range.as_deref()).await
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

async fn user_playing_items(
    State(_s): State<JellyfinState>,
    Path(_user): Path<String>,
) -> Json<serde_json::Value> {
    Json(json!({ "Items": [], "TotalRecordCount": 0, "StartIndex": 0 }))
}

fn rows_to_items(rows: &[sqlx::sqlite::SqliteRow], language: &str) -> Vec<serde_json::Value> {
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
                metadata_json: r.try_get("metadata_json").ok().flatten(),
            };
            item_json(&item, language)
        })
        .collect()
}

async fn user_resume_items(
    State(s): State<JellyfinState>,
    headers: axum::http::HeaderMap,
    Path(_user): Path<String>,
) -> Json<serde_json::Value> {
    resume_items_response(&s, &headers).await
}

async fn user_resume_all(
    State(s): State<JellyfinState>,
    headers: axum::http::HeaderMap,
) -> Json<serde_json::Value> {
    resume_items_response(&s, &headers).await
}

async fn resume_items_response(
    s: &JellyfinState,
    headers: &axum::http::HeaderMap,
) -> Json<serde_json::Value> {
    let language = audio::display_language(s, headers).await;
    let rows = match &s.pool {
        Some(pool) => sqlx::query(
            "SELECT m.id, m.kind, m.title, m.year, m.path, m.size, m.mtime, m.metadata_json
             FROM media_items m JOIN playback_state p ON p.item_id = m.id
             WHERE p.position_seconds > 0 AND p.watched = 0
             ORDER BY p.updated_at DESC LIMIT 50",
        )
        .fetch_all(pool)
        .await
        .unwrap_or_default(),
        None => Vec::new(),
    };
    let items = rows_to_items(&rows, &language);
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
}

async fn user_items_latest(
    State(s): State<JellyfinState>,
    headers: axum::http::HeaderMap,
    Path(_user): Path<String>,
) -> Json<serde_json::Value> {
    let language = audio::display_language(&s, &headers).await;
    let rows = match &s.pool {
        Some(pool) => sqlx::query(
            "SELECT id, kind, title, year, path, size, mtime, metadata_json FROM media_items ORDER BY updated_at DESC LIMIT 20",
        )
        .fetch_all(pool)
        .await
        .unwrap_or_default(),
        None => Vec::new(),
    };
    Json(json!(rows_to_items(&rows, &language)))
}

async fn user_latest_items(
    State(s): State<JellyfinState>,
    headers: axum::http::HeaderMap,
    Path(_user): Path<String>,
) -> Json<serde_json::Value> {
    let language = audio::display_language(&s, &headers).await;
    let rows = match &s.pool {
        Some(pool) => sqlx::query(
            "SELECT id, kind, title, year, path, size, mtime, metadata_json FROM media_items ORDER BY updated_at DESC LIMIT 20",
        )
        .fetch_all(pool)
        .await
        .unwrap_or_default(),
        None => Vec::new(),
    };
    let items = rows_to_items(&rows, &language);
    let total = items.len();
    Json(json!({ "Items": items, "TotalRecordCount": total, "StartIndex": 0 }))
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
    let token = sessions::auth_token(&headers);
    let user_id = sessions::user_id_for_token(&s, &token);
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
        let token = sessions::auth_token(&headers);
        let user_id = sessions::user_id_for_token(&s, &token);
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
        "Key": id,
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
        "Key": id,
        "ItemId": id,
        "Played": false,
        "PlaybackPositionTicks": 0,
        "PlayCount": 0,
        "IsFavorite": false,
    }))
}
