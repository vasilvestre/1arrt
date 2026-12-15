pub mod mcp;

pub mod system;
pub mod update;
use system::*;

#[cfg(feature = "arr")]
pub mod downloads;

pub mod branding;
pub mod guests;
pub mod library;
pub mod users;
use branding::*;
use guests::*;
use users::*;

#[cfg(feature = "arr")]
pub mod arr;

#[cfg(feature = "media")]
pub mod sync;
#[cfg(feature = "media")]
use sync::*;
#[cfg(feature = "plugins")]
pub mod plugins;
#[cfg(feature = "plugins")]
use plugins::*;

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Row, SqlitePool};
use std::sync::{Arc, Mutex};

#[cfg(feature = "arr")]
use crate::api::arr::release_settings::{apply_release_profiles, apply_restrictions};
#[cfg(feature = "arr")]
use crate::api::downloads::grabs::{apply_blacklist, grab_release, redact_url, release_url};
use crate::auth::CurrentUser;
use crate::domain::Error;

/// Language the library lists titles in for this viewer: their own setting,
/// else the shared `default` setting, else the UI language the server was last
/// set to, else empty (keep the stored title).
pub(crate) async fn display_language(pool: &SqlitePool, current: Option<&CurrentUser>) -> String {
    let user = current
        .and_then(|current| current.id.clone())
        .filter(|id| !id.trim().is_empty())
        .unwrap_or_else(|| "default".to_string());
    let lookup = |user: String| async move {
        sqlx::query_scalar::<_, String>(
            "SELECT metadata_language FROM user_player_settings WHERE user_id = ?",
        )
        .bind(user)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
    };
    let language = lookup(user.clone()).await;
    if language.is_empty() && user != "default" {
        let shared = lookup("default".to_string()).await;
        if !shared.is_empty() {
            return shared;
        }
    } else if !language.is_empty() {
        return language;
    }
    // Nobody picked a metadata language, so follow the language the interface
    // itself is shown in. Without this, translations stay unused on a server
    // where only the UI language was ever set.
    sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = 'ui_language'")
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}
#[cfg(feature = "arr")]
use crate::download::DownloadClient;
#[cfg(feature = "arr")]
use crate::indexers::{self, Indexer, IndexerConfig, IndexerKind, LocalTestIndexer, Release};
#[cfg(feature = "media")]
use crate::media::matching::{
    CONFIRMATION_THRESHOLD, Match, MatchClass, MatchQuery, best_match, evaluate, score,
};
#[cfg(feature = "media")]
use crate::media::metadata::{
    MetadataCache, MetadataError, MovieMetadata, SearchCandidate, SeasonMetadata, SeriesMetadata,
    TmdbProvider,
};

#[derive(Clone)]
pub struct AppState {
    #[cfg(feature = "arr")]
    pub indexers: Arc<Mutex<Vec<IndexerConfig>>>,
    #[cfg(feature = "arr")]
    pub downloads: Arc<Mutex<Vec<String>>>,
    /// Optional database pool. Without it, indexers stay in memory.
    pub db: Option<SqlitePool>,
    #[cfg(feature = "arr")]
    pub download_client: Arc<Mutex<Option<Arc<crate::download::QBittorrentClient>>>>,
    #[cfg(feature = "arr")]
    pub download_client_cfgs: Arc<Mutex<Vec<DownloadClientCfg>>>,
    pub completed_downloads: Arc<Mutex<Option<std::path::PathBuf>>>,
    pub roots: Arc<Mutex<crate::config::Roots>>,
    pub library_root: Option<std::path::PathBuf>,
    pub scan_roots: Vec<std::path::PathBuf>,
    /// TMDB client, `None` without a key. Settings can set or change the key while the
    /// server runs, so read it through `tmdb()` and replace it with `set_tmdb()`.
    #[cfg(feature = "media")]
    pub tmdb: Arc<std::sync::RwLock<Option<Arc<TmdbProvider>>>>,
    /// TheTVDB client: an alternate to TMDB, picked per kind (anime, say) in
    /// Settings > General > Metadata. `None` without a key.
    #[cfg(feature = "media")]
    pub tvdb: Arc<std::sync::RwLock<Option<Arc<crate::media::tvdb::TvdbProvider>>>>,
    #[cfg(feature = "media")]
    pub scan_progress: Arc<tokio::sync::broadcast::Sender<crate::domain::ScanProgress>>,
    #[cfg(feature = "media")]
    pub playback: Arc<crate::media::streaming::PlaybackService>,
    pub config: Option<crate::config::Config>,
    /// Grab-to-library transitions; see [`crate::download::pipeline`].
    #[cfg(feature = "arr")]
    pub pipeline: Arc<crate::download::pipeline::Events>,
    /// WASM notification-formatter plugins loaded at startup. See
    /// `docs/interop.md` §4.4.
    #[cfg(feature = "plugins")]
    pub plugins: Arc<crate::plugins::PluginHost>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            #[cfg(feature = "arr")]
            indexers: Arc::new(Mutex::new(Vec::new())),
            #[cfg(feature = "arr")]
            downloads: Arc::new(Mutex::new(Vec::new())),
            db: None,
            #[cfg(feature = "arr")]
            download_client: Arc::new(Mutex::new(None)),
            #[cfg(feature = "arr")]
            download_client_cfgs: Arc::new(Mutex::new(Vec::new())),
            completed_downloads: Arc::new(Mutex::new(None)),
            roots: Arc::new(Mutex::new(crate::config::Roots::default())),
            library_root: None,
            scan_roots: Vec::new(),
            #[cfg(feature = "media")]
            tmdb: Default::default(),
            #[cfg(feature = "media")]
            tvdb: Default::default(),
            #[cfg(feature = "media")]
            scan_progress: Arc::new(tokio::sync::broadcast::channel(64).0),
            #[cfg(feature = "media")]
            playback: Arc::new(crate::media::streaming::PlaybackService::new()),
            config: None,
            #[cfg(feature = "arr")]
            pipeline: Arc::new(crate::download::pipeline::events()),
            #[cfg(feature = "plugins")]
            plugins: Arc::new(crate::plugins::PluginHost::empty()),
        }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct DownloadClientCfg {
    /// The `download_clients.id` row id. `None` for a config built in memory
    /// (tests, config-file fallback) that was never persisted.
    pub id: Option<i64>,
    pub kind: String,
    pub name: String,
    pub url: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub save_path: Option<String>,
    pub category: Option<String>,
    pub tags: Option<String>,
    /// Scoped credential for `/api/v1/download-clients/{id}/proxy/*path`.
    /// Exposed to the caller only once, from `add_download_client`'s
    /// response; never echoed back by `list_download_clients` or
    /// `debug_config`.
    pub proxy_token: Option<String>,
}

impl AppState {
    #[cfg(feature = "media")]
    pub fn set_tmdb(&self, provider: Option<Arc<TmdbProvider>>) {
        *self.tmdb.write().unwrap() = provider;
    }

    #[cfg(feature = "media")]
    pub fn tmdb_configured(&self) -> bool {
        self.tmdb.read().unwrap().is_some()
    }

    #[cfg(feature = "media")]
    pub fn set_tvdb(&self, provider: Option<Arc<crate::media::tvdb::TvdbProvider>>) {
        *self.tvdb.write().unwrap() = provider;
    }

    #[cfg(feature = "media")]
    pub fn tvdb_configured(&self) -> bool {
        self.tvdb.read().unwrap().is_some()
    }

    /// `path` as a client must request it: behind `url_base` when one is set.
    pub fn url(&self, path: &str) -> String {
        let base = self.config.as_ref().map_or("", |c| c.url_base.as_str());
        format!("{base}{path}")
    }

    /// Create state and load persisted indexers from the `indexers` table.
    pub async fn from_pool(db: SqlitePool) -> Result<Self, Error> {
        #[cfg(feature = "arr")]
        let indexers = load_indexers(&db).await?;
        #[cfg(feature = "arr")]
        let download_clients = load_download_clients(&db).await?;
        #[cfg(feature = "arr")]
        let client = download_clients.first().map(|c| {
            Arc::new(crate::download::QBittorrentClient::new(
                c.url.clone(),
                c.username.clone().unwrap_or_default(),
                c.password.clone().unwrap_or_default(),
            ))
        });
        Ok(Self {
            #[cfg(feature = "arr")]
            indexers: Arc::new(Mutex::new(indexers)),
            #[cfg(feature = "arr")]
            downloads: Arc::new(Mutex::new(Vec::new())),
            db: Some(db),
            #[cfg(feature = "arr")]
            download_client: Arc::new(Mutex::new(client)),
            #[cfg(feature = "arr")]
            download_client_cfgs: Arc::new(Mutex::new(download_clients)),
            completed_downloads: Arc::new(Mutex::new(None)),
            roots: Arc::new(Mutex::new(crate::config::Roots::default())),
            library_root: None,
            scan_roots: Vec::new(),
            #[cfg(feature = "media")]
            tmdb: Default::default(),
            #[cfg(feature = "media")]
            tvdb: Default::default(),
            #[cfg(feature = "media")]
            scan_progress: Arc::new(tokio::sync::broadcast::channel(64).0),
            #[cfg(feature = "media")]
            playback: Arc::new(crate::media::streaming::PlaybackService::new()),
            config: None,
            #[cfg(feature = "arr")]
            pipeline: Arc::new(crate::download::pipeline::events()),
            #[cfg(feature = "plugins")]
            plugins: Arc::new(crate::plugins::PluginHost::empty()),
        })
    }

    pub async fn with_db(db: SqlitePool) -> Result<Self, Error> {
        Self::from_pool(db).await
    }

    pub async fn from_pool_with_config(
        db: SqlitePool,
        cfg: &crate::config::Config,
    ) -> Result<Self, Error> {
        #[cfg(feature = "media")]
        let cache_pool = db.clone();
        let db_for_roots = db.clone();
        let mut state = Self::from_pool(db).await?;
        // config fallback
        #[cfg(feature = "arr")]
        if state.download_client_cfgs.lock().unwrap().is_empty() {
            if let Some(q) = &cfg.downloads.qbittorrent {
                let password =
                    std::env::var("ONERARRT_QBIT_PASSWORD").unwrap_or_else(|_| q.password.clone());
                let cfgc = DownloadClientCfg {
                    id: None,
                    kind: "qbittorrent".to_string(),
                    name: "qBittorrent".to_string(),
                    url: q.url.clone(),
                    username: Some(q.username.clone()),
                    password: Some(password.clone()),
                    save_path: None,
                    category: None,
                    tags: None,
                    proxy_token: None,
                };
                state.download_client_cfgs.lock().unwrap().push(cfgc);
                let client = crate::download::QBittorrentClient::with_paths(
                    q.url.clone(),
                    q.username.clone(),
                    password,
                    q.save_path.clone(),
                    q.category.clone(),
                    None,
                );
                state.download_client = Arc::new(Mutex::new(Some(Arc::new(client))));
            }
        } else {
            // rebuild client from persisted cfg
            if let Some(c) = state.download_client_cfgs.lock().unwrap().first() {
                let password = c.password.clone().unwrap_or_default();
                let client = crate::download::QBittorrentClient::with_paths(
                    c.url.clone(),
                    c.username.clone().unwrap_or_default(),
                    password,
                    c.save_path.clone(),
                    c.category.clone(),
                    c.tags.clone(),
                );
                state.download_client = Arc::new(Mutex::new(Some(Arc::new(client))));
            }
        }
        if cfg.completed_downloads.is_some() {
            *state.completed_downloads.lock().unwrap() = cfg.completed_downloads.clone();
        }
        // Merge persisted library roots (DB) over config.toml roots.
        if let Ok(db_roots) = crate::db::load_library_roots(&db_for_roots).await {
            let mut merged = cfg.roots.clone();
            if db_roots.movies.is_some() {
                merged.movies = db_roots.movies;
            }
            if db_roots.tv.is_some() {
                merged.tv = db_roots.tv;
            }
            if db_roots.anime.is_some() {
                merged.anime = db_roots.anime;
            }
            if db_roots.music.is_some() {
                merged.music = db_roots.music;
            }
            if db_roots.trash.is_some() {
                merged.trash = db_roots.trash;
            }
            *state.roots.lock().unwrap() = merged.clone();
            let mut cfg = cfg.clone();
            cfg.roots = merged;
            state.config = Some(cfg.clone());
            state.scan_roots = cfg.all_roots().into_iter().map(|(_, p)| p).collect();
            if state.library_root.is_none() {
                state.library_root = cfg.roots.movies.clone();
            }
        } else {
            *state.roots.lock().unwrap() = cfg.roots.clone();
            state.config = Some(cfg.clone());
            state.scan_roots = cfg.all_roots().into_iter().map(|(_, p)| p).collect();
            if state.library_root.is_none() {
                state.library_root = cfg.roots.movies.clone();
            }
        }
        #[cfg(feature = "media")]
        {
            // A key saved from Settings wins over config.toml and the environment.
            let saved = sqlx::query_scalar::<_, String>(
                "SELECT value FROM settings WHERE key = 'tmdb_api_key'",
            )
            .fetch_optional(&db_for_roots)
            .await
            .ok()
            .flatten();
            let key = saved.or_else(|| config_tmdb_key(Some(cfg)));
            state.set_tmdb(tmdb_from_key(cache_pool, key)?);
            let saved_tvdb = sqlx::query_scalar::<_, String>(
                "SELECT value FROM settings WHERE key = 'tvdb_api_key'",
            )
            .fetch_optional(&db_for_roots)
            .await
            .ok()
            .flatten()
            .or_else(env_tvdb_key);
            state.set_tvdb(tvdb_from_key(saved_tvdb));
            let saved = sqlx::query_scalar::<_, String>(
                "SELECT value FROM settings WHERE key = 'transcode'",
            )
            .fetch_optional(&db_for_roots)
            .await
            .ok()
            .flatten()
            .and_then(|value| serde_json::from_str(&value).ok());
            if let Some(saved) = saved {
                crate::media::streaming::set_transcode_settings(saved);
            }
            // A folder saved from Settings wins over config.toml.
            if let Some(saved) = sqlx::query_scalar::<_, String>(
                "SELECT value FROM settings WHERE key = 'completed_downloads'",
            )
            .fetch_optional(&db_for_roots)
            .await
            .ok()
            .flatten()
            {
                *state.completed_downloads.lock().unwrap() = Some(saved.into());
            }
        }
        #[cfg(feature = "plugins")]
        {
            let dir =
                std::env::var("ONERARRT_PLUGINS_DIR").unwrap_or_else(|_| "plugins".to_string());
            state.plugins = Arc::new(crate::plugins::PluginHost::load(dir));
        }
        Ok(state)
    }
}

/// The TMDB key from config.toml, else `ONERARRT_TMDB_API_KEY`.
#[cfg(feature = "media")]
pub(crate) fn config_tmdb_key(cfg: Option<&crate::config::Config>) -> Option<String> {
    config_file_tmdb_key(cfg).or_else(env_tmdb_key)
}

/// The TMDB key written in config.toml, including the legacy downloads block.
#[cfg(feature = "media")]
pub(crate) fn config_file_tmdb_key(cfg: Option<&crate::config::Config>) -> Option<String> {
    cfg.and_then(|cfg| {
        cfg.tmdb_api_key.clone().or_else(|| {
            cfg.downloads
                .qbittorrent
                .as_ref()
                .and_then(|q| q.tmdb_api_key.clone())
        })
    })
    .filter(|k| !k.trim().is_empty())
}

/// The TMDB key from `ONERARRT_TMDB_API_KEY`. A deployment sets it so the demo it serves
/// keeps its own key: the settings page reports this source and refuses to replace it.
#[cfg(feature = "media")]
pub(crate) fn env_tmdb_key() -> Option<String> {
    std::env::var("ONERARRT_TMDB_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
}

/// The TVDB key from `ONERARRT_TVDB_API_KEY`, under the same rule as TMDB: a deployment
/// keeps its own key, so the settings page refuses to replace it.
#[cfg(feature = "media")]
pub(crate) fn env_tvdb_key() -> Option<String> {
    std::env::var("ONERARRT_TVDB_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
}

#[cfg(feature = "media")]
/// Build the TMDB client from the config key or `ONERARRT_TMDB_API_KEY`.
///
/// The cache shares the application database so searches and details survive restarts.
/// The image base stays at the compiled default until `load_configuration` runs.
pub(crate) fn tmdb_from_key(
    db: SqlitePool,
    api_key: Option<String>,
) -> Result<Option<Arc<TmdbProvider>>, Error> {
    let Some(api_key) = api_key else {
        return Ok(None);
    };
    if api_key.trim().is_empty() {
        return Ok(None);
    }
    let provider = TmdbProvider::new(api_key)
        .map_err(|error| Error::Other(error.to_string()))?
        .with_cache(MetadataCache::new(db));
    Ok(Some(Arc::new(provider)))
}

#[cfg(feature = "media")]
/// Build the TVDB client from a key, or `None` without one.
pub(crate) fn tvdb_from_key(
    api_key: Option<String>,
) -> Option<Arc<crate::media::tvdb::TvdbProvider>> {
    let api_key = api_key?;
    if api_key.trim().is_empty() {
        return None;
    }
    Some(Arc::new(crate::media::tvdb::TvdbProvider::new(api_key)))
}

#[cfg(feature = "arr")]
#[derive(Deserialize)]
pub(crate) struct IndexerReq {
    name: String,
    #[serde(default)]
    kind: IndexerKind,
    url: String,
    #[serde(default, alias = "apiKey")]
    api_key: Option<String>,
    #[serde(default)]
    categories: Vec<i32>,
}

#[cfg(feature = "arr")]
impl IndexerReq {
    fn into_config(self) -> Result<IndexerConfig, ApiError> {
        let name = self.name.trim().to_string();
        let url = self.url.trim().to_string();
        if name.is_empty() {
            return Err(ApiError::bad_request("indexer name is required"));
        }
        if url.is_empty() {
            return Err(ApiError::bad_request("indexer URL is required"));
        }
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err(ApiError::bad_request(
                "indexer URL must start with http:// or https://",
            ));
        }
        Ok(IndexerConfig {
            name,
            kind: self.kind,
            url,
            api_key: self.api_key.filter(|key| !key.is_empty()),
            categories: self.categories,
        })
    }
}

#[cfg(feature = "arr")]
#[derive(Deserialize)]
pub(crate) struct TestIndexerReq {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    kind: IndexerKind,
    url: String,
    #[serde(default, alias = "apiKey")]
    api_key: Option<String>,
    #[serde(default)]
    categories: Vec<i32>,
}

#[cfg(feature = "arr")]
impl TestIndexerReq {
    fn into_config(self) -> Result<IndexerConfig, ApiError> {
        let name = self.name.unwrap_or_else(|| "test".to_string());
        IndexerReq {
            name,
            kind: self.kind,
            url: self.url,
            api_key: self.api_key,
            categories: self.categories,
        }
        .into_config()
    }
}

#[derive(Deserialize)]
pub(crate) struct SearchQuery {
    q: Option<String>,
    indexer: Option<String>,
    profile: Option<String>,
    #[serde(default)]
    strict: bool,
}

pub fn router() -> Router {
    router_with_state(AppState::default())
}

pub fn router_with_state(state: AppState) -> Router {
    #[cfg_attr(not(any(feature = "media", feature = "arr")), allow(unused_mut))]
    let mut router = Router::new()
        .route("/api/v1/tasks", get(list_tasks))
        .route("/api/v1/stats", get(stats))
        .route("/api/v1/api-keys", get(list_api_keys).post(create_api_key))
        .route("/api/v1/users", get(list_users).post(create_user))
        .route("/api/v1/users/{id}/role", post(set_user_role))
        .route("/api/v1/users/{id}", delete(delete_user))
        .route("/api/v1/guest", get(guest_status))
        .route(
            "/api/v1/guest-links",
            get(list_guest_links).post(create_guest_link),
        )
        .route("/api/v1/guest-links/{id}", delete(revoke_guest_link))
        .route(
            "/api/v1/guest-links/{id}/sessions",
            get(list_guest_sessions),
        )
        .route(
            "/api/v1/guest-links/{id}/sessions/{session}",
            delete(stop_guest_session),
        )
        .route("/api/v1/api-keys/{id}", delete(delete_api_key))
        .route(
            "/api/v1/users/{user}/libraries",
            get(list_user_libraries).post(set_user_libraries),
        )
        .route(
            "/api/v1/users/{user}/settings",
            get(get_user_settings).post(set_user_settings),
        )
        .route("/api/v1/users/{user}/quota", get(get_quota).post(set_quota))
        .route(
            "/api/v1/users/{user}/permissions",
            get(get_user_permissions).post(set_user_permissions),
        )
        .route(
            "/api/v1/users/{user}/watchlist",
            get(list_watchlist).post(add_watchlist),
        )
        .route(
            "/api/v1/users/{user}/watchlist/import",
            post(import_watchlist),
        )
        .route(
            "/api/v1/auth/password-reset/request",
            post(request_password_reset),
        )
        .route(
            "/api/v1/auth/password-reset/confirm",
            post(confirm_password_reset),
        )
        .route("/api/v1/quickconnect/initiate", post(quickconnect_initiate))
        .route(
            "/api/v1/quickconnect/authorize",
            post(quickconnect_authorize),
        )
        .route("/api/v1/quickconnect/status", get(quickconnect_status))
        .route("/api/v1/free-space", get(free_space))
        .route("/api/v1/history", get(list_history))
        .route(
            "/api/v1/exclusions",
            get(list_exclusions).post(add_exclusion),
        )
        .route("/api/v1/exclusions/{id}", delete(delete_exclusion))
        .route("/api/v1/version", get(version))
        .route("/api/v1/update", get(update::check_update))
        .route("/api/v1/update/install", post(update::install_update))
        .route("/api/v1/openapi.json", get(openapi))
        .route("/api/v1/capabilities", get(capabilities))
        .route("/api/v1/debug/routes", get(debug_routes))
        .route("/api/v1/debug/schema", get(debug_schema))
        .route("/api/v1/debug/health", get(debug_health))
        .route("/api/v1/debug/logs", get(debug_logs))
        .route("/api/v1/debug/pprof", get(debug_pprof))
        .route("/api/v1/system/performance", get(performance))
        .route("/api/v1/audit", get(list_audit))
        .route(
            "/api/v1/settings/general",
            get(get_general_settings).post(save_general_settings),
        )
        .merge(library::routes());

    #[cfg(feature = "plugins")]
    if crate::features::enabled(crate::features::PLUGINS) {
        router = router.route("/api/v1/plugins", get(list_plugins).post(set_plugin));
    }

    #[cfg(feature = "arr")]
    {
        router = router.merge(arr::routes()).merge(downloads::routes());

        if crate::features::enabled("arr") {
            router = router
                .route("/api/v1/indexers", get(list_indexers).post(add_indexer))
                .route("/api/v1/indexers/{id}", delete(delete_indexer))
                .route("/api/v1/indexers/test", post(test_indexer))
                .route("/api/v1/search", get(search))
                .route("/api/v1/profiles", get(list_profiles).post(save_profile))
                .route("/api/v1/profiles/{id}", delete(delete_profile))
                .route("/api/v1/downloads", get(list_downloads).post(add_download))
                .route("/api/v1/downloads/{hash}/pause", post(pause_download))
                .route("/api/v1/downloads/{hash}/resume", post(resume_download))
                .route("/api/v1/downloads/{hash}", delete(delete_download))
                .route(
                    "/api/v1/settings/completed-downloads",
                    post(set_completed_downloads),
                )
                .route(
                    "/api/v1/download-clients",
                    get(list_download_clients).post(add_download_client),
                )
                .route("/api/v1/download-clients/test", post(test_download_client))
                .route(
                    "/api/v1/download-clients/{name}",
                    delete(delete_download_client),
                )
                .route("/api/v1/debug/config", get(debug_config));
        }
    }

    #[cfg(feature = "arr")]
    #[cfg(feature = "webhooks_in")]
    if crate::features::enabled("webhooks_in") {
        router = router.merge(downloads::webhook_routes());
    }

    #[cfg(feature = "media")]
    if crate::features::enabled("media") {
        router = router
            .route("/api/v1/scan", post(scan_now))
            .route("/api/v1/rebuild-index", post(rebuild_index))
            .route("/api/v1/events", get(events))
            .route("/api/v1/roots", get(list_roots).post(save_roots))
            .route("/api/v1/system/hwaccel", get(hwaccel_capabilities))
            .route("/api/v1/system/encoders", get(encoder_capabilities))
            .route(
                "/api/v1/settings/transcode",
                get(get_transcode_settings).post(save_transcode_settings),
            )
            .route("/api/v1/sync/manifest", get(sync_manifest))
            .route("/api/v1/items/{id}/download", get(download_item))
            .route(
                "/api/v1/player-settings",
                get(get_player_settings).post(save_player_settings),
            );
    }

    router.with_state(state)
}

#[cfg(feature = "arr")]
fn public_indexer(cfg: &IndexerConfig) -> serde_json::Value {
    json!({
        "name": cfg.name,
        "kind": cfg.kind,
        "url": cfg.url,
        "has_api_key": cfg.api_key.is_some(),
        "categories": cfg.categories,
    })
}

#[cfg(feature = "arr")]
async fn list_indexers(State(s): State<AppState>) -> Json<Vec<serde_json::Value>> {
    let configs = s.indexers.lock().unwrap().clone();
    Json(configs.iter().map(public_indexer).collect())
}

#[cfg(feature = "arr")]
async fn add_indexer(
    State(s): State<AppState>,
    Json(req): Json<IndexerReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let cfg = req.into_config()?;
    if let Some(db) = &s.db {
        insert_indexer(db, &cfg).await?;
        insert_audit(db, "indexer.add", Some(&cfg.name), "api", "ok").await;
    }
    tracing::info!(name = %cfg.name, kind = %cfg.kind, "indexer added");
    let public = public_indexer(&cfg);
    s.indexers.lock().unwrap().push(cfg);
    Ok((StatusCode::CREATED, Json(public)))
}

#[cfg(feature = "arr")]
async fn delete_indexer(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let cfg = {
        let indexers = s.indexers.lock().unwrap();
        let pos = indexer_position(&indexers, &id)
            .ok_or_else(|| ApiError::not_found(format!("indexer not found: {id}")))?;
        indexers[pos].clone()
    };
    if let Some(db) = &s.db {
        delete_indexer_row(db, &cfg).await?;
        insert_audit(db, "indexer.delete", Some(&cfg.name), "api", "ok").await;
    }
    let mut indexers = s.indexers.lock().unwrap();
    if let Some(pos) = indexers.iter().position(|candidate| candidate == &cfg) {
        indexers.remove(pos);
    }
    tracing::info!(name = %cfg.name, "indexer deleted");
    Ok(StatusCode::OK)
}

#[cfg(feature = "arr")]
async fn test_indexer(
    Json(req): Json<TestIndexerReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let cfg = req.into_config()?;
    tracing::info!(name = %cfg.name, kind = %cfg.kind, url = %cfg.url, "testing indexer");
    match indexers::build_indexer(&cfg).test().await {
        Ok(()) => Ok(Json(json!({"ok": true}))),
        Err(err) => {
            tracing::warn!(name = %cfg.name, error = %err, "indexer test failed");
            Err(ApiError::bad_request(err.to_string()))
        }
    }
}

#[cfg(feature = "arr")]
async fn list_profiles(State(s): State<AppState>) -> Json<serde_json::Value> {
    let mut list = Vec::new();
    for (id, _) in crate::quality::BUILTIN_PROFILES {
        if let Ok(profile) = crate::quality::builtin_profile(id) {
            list.push(profile_json(id, &profile));
        }
    }
    if let Some(pool) = &s.db
        && let Ok(rows) = crate::quality::stored_profiles(pool).await
    {
        for row in rows {
            // A stored row with a built-in key is an edited copy of that
            // profile, already listed above.
            if crate::quality::BUILTIN_PROFILES
                .iter()
                .any(|(id, _)| *id == row.name)
            {
                continue;
            }
            if let Ok(profile) = crate::quality::QualityProfile::from_toml_str(&row.body) {
                list.push(profile_json(&row.name, &profile));
            }
        }
    }
    Json(json!(list))
}

/// One profile as the request picker reads it. `id` is what a request stores,
/// `name` is what a person reads, and the language tiers say in order which
/// releases the profile accepts.
#[cfg(feature = "arr")]
fn profile_json(id: &str, profile: &crate::quality::QualityProfile) -> serde_json::Value {
    json!({
        "id": id,
        "name": profile.name,
        "builtin": crate::quality::builtin_profile(id).is_ok(),
        "cutoff": profile.cutoff.map(|q| q.to_string()),
        "qualities": profile.allowed.iter().map(|q| q.to_string()).collect::<Vec<_>>(),
        "languages": profile.languages,
        "required_audio": profile.required_audio,
        "language_tiers": profile.language_tiers.iter().map(|tier| json!({
            "name": tier.name,
            "score": tier.score,
            "audio": tier.audio,
            "subs": tier.subs,
        })).collect::<Vec<_>>(),
        "custom_formats": profile.custom_formats.iter().map(|f| json!({"name": f.name, "score": f.score})).collect::<Vec<_>>(),
    })
}

/// `skip_serializing_if` predicate for the slice fields of [`ProfileToml`].
#[cfg(feature = "arr")]
fn slice_is_empty<T>(slice: &&[T]) -> bool {
    slice.is_empty()
}

/// The fields the settings form edits, rendered to TOML on save. A profile
/// made here cannot carry size ranges or custom formats, which stay a
/// hand-written TOML feature.
#[cfg(feature = "arr")]
#[derive(serde::Serialize)]
struct ProfileToml<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    cutoff: Option<&'a str>,
    #[serde(skip_serializing_if = "slice_is_empty")]
    allowed: &'a [String],
    #[serde(skip_serializing_if = "slice_is_empty")]
    required_audio: &'a [String],
    #[serde(skip_serializing_if = "slice_is_empty")]
    language_tiers: &'a [crate::quality::LanguageTier],
}

#[cfg(feature = "arr")]
#[derive(serde::Deserialize)]
struct ProfileReq {
    #[serde(default)]
    id: String,
    name: String,
    #[serde(default)]
    cutoff: Option<String>,
    #[serde(default)]
    allowed: Vec<String>,
    #[serde(default)]
    required_audio: Vec<String>,
    #[serde(default)]
    language_tiers: Vec<crate::quality::LanguageTier>,
}

/// A stable id from a profile name: `Anime FR` becomes `anime-fr`.
#[cfg(feature = "arr")]
fn profile_id(name: &str) -> String {
    let mut id = String::new();
    for c in name.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.ends_with('-') && !id.is_empty() {
            id.push('-');
        }
    }
    id.trim_end_matches('-').to_string()
}

/// `POST /api/v1/profiles`: create or replace a custom profile. Admin only.
#[cfg(feature = "arr")]
async fn save_profile(
    State(s): State<AppState>,
    user: Option<axum::Extension<crate::auth::CurrentUser>>,
    Json(req): Json<ProfileReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    let pool = db_pool(&s)?;
    let name = req.name.trim();
    if name.is_empty() {
        return Err(ApiError::bad_request("profile name is empty"));
    }
    let id = profile_id(if req.id.trim().is_empty() {
        name
    } else {
        req.id.trim()
    });
    if id.is_empty() {
        return Err(ApiError::bad_request(
            "profile name has no letters or digits to build an id from",
        ));
    }
    if crate::quality::builtin_profile(&id).is_ok() {
        return Err(ApiError::bad_request(format!(
            "{id} is a built-in profile; pick another name"
        )));
    }
    let cutoff = req
        .cutoff
        .as_deref()
        .map(str::trim)
        .filter(|cutoff| !cutoff.is_empty());
    let doc = ProfileToml {
        name,
        cutoff,
        allowed: &req.allowed,
        required_audio: &req.required_audio,
        language_tiers: &req.language_tiers,
    };
    let body = toml::to_string_pretty(&doc)
        .map_err(|e| ApiError::bad_request(format!("profile toml: {e}")))?;
    let profile = crate::quality::QualityProfile::from_toml_str(&body)
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    crate::quality::save_profile(pool, &id, &body)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(profile_json(&id, &profile)))
}

/// `DELETE /api/v1/profiles/{id}`: remove a custom profile. Admin only, and
/// built-in profiles stay put.
#[cfg(feature = "arr")]
async fn delete_profile(
    State(s): State<AppState>,
    Path(id): Path<String>,
    user: Option<axum::Extension<crate::auth::CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    if crate::quality::builtin_profile(&id).is_ok() {
        return Err(ApiError::bad_request(format!(
            "{id} is a built-in profile and cannot be deleted"
        )));
    }
    let pool = db_pool(&s)?;
    crate::quality::delete_profile(pool, &id)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({ "deleted": id })))
}

#[cfg(feature = "arr")]
/// The profile to rank with when the request names none, or names one that
/// no longer exists.
fn fallback_profile() -> Result<crate::quality::QualityProfile, ApiError> {
    crate::quality::builtin_profile("hd-1080p")
        .or_else(|_| {
            crate::quality::builtin_profiles()
                .ok()
                .and_then(|mut p| p.drain(..).next())
                .ok_or_else(|| crate::domain::Error::Other("no profile".into()))
        })
        .map_err(ApiError::from)
}

#[cfg(feature = "arr")]
async fn fulfill_request(state: &AppState, item: &RequestRow) -> Result<(), ApiError> {
    let client = state
        .download_client
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| ApiError::bad_request("no download client configured"))?;
    let configured = state.indexers.lock().unwrap().clone();
    let releases = if configured.is_empty() {
        LocalTestIndexer::default()
            .search(&item.title)
            .await
            .map_err(ApiError::from)?
    } else {
        let mut releases = Vec::new();
        for cfg in &configured {
            let c = indexers::build_indexer(cfg);
            if let Ok(mut found) = c.search(&item.title).await {
                releases.append(&mut found);
            }
        }
        if releases.is_empty() {
            LocalTestIndexer::default()
                .search(&item.title)
                .await
                .map_err(ApiError::from)?
        } else {
            releases
        }
    };
    let releases = apply_blacklist(state, releases).await;
    if releases.is_empty() {
        return Err(ApiError::not_found("no releases found"));
    }
    let requested_profile: Option<String> = match &state.db {
        Some(pool) => sqlx::query_scalar("SELECT quality_profile_id FROM requests WHERE id = ?")
            .bind(item.id)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten(),
        None => None,
    };
    let profile = match (&requested_profile, &state.db) {
        (Some(name), Some(pool)) if !name.trim().is_empty() => {
            match crate::quality::resolve_profile(pool, name).await {
                Ok(profile) => profile,
                Err(error) => {
                    tracing::warn!(profile = %name, %error, "unknown request profile; ranking with hd-1080p");
                    fallback_profile()?
                }
            }
        }
        _ => fallback_profile()?,
    };
    let ranked = crate::quality::rank(&profile, &releases);
    let (best, _) = ranked
        .into_iter()
        .next()
        .ok_or_else(|| ApiError::not_found("no releases"))?;
    let url = release_url(&best);
    if url.is_empty() {
        return Err(ApiError::bad_request("no download url"));
    }
    let release = crate::download::pipeline::Release {
        url: &url,
        title: &best.title,
        request_id: Some(item.id),
        item_id: None,
    };
    let hash = grab_release(state, client.as_ref(), release).await?;
    tracing::info!(id = item.id, title = %item.title, hash = ?hash, "request grabbed");
    Ok(())
}

#[cfg(feature = "arr")]
fn apply_profile(releases: Vec<Release>, profile_name: Option<&str>, strict: bool) -> Vec<Release> {
    let name = profile_name.unwrap_or("hd-1080p");
    let Ok(profile) = crate::quality::builtin_profile(name) else {
        tracing::warn!(profile = %name, "unknown quality profile; returning unranked results");
        return releases;
    };
    let ranked = crate::quality::rank(&profile, &releases);
    if strict {
        ranked
            .into_iter()
            .filter(|(_, score)| score.rejected.is_none())
            .map(|(release, _)| release)
            .collect()
    } else {
        ranked.into_iter().map(|(release, _)| release).collect()
    }
}

#[cfg(feature = "arr")]
async fn search(
    State(s): State<AppState>,
    Query(q): Query<SearchQuery>,
) -> Result<Json<Vec<Release>>, ApiError> {
    let query = q.q.unwrap_or_default();
    let configured = s.indexers.lock().unwrap().clone();

    if configured.is_empty() {
        tracing::info!(
            query = %query,
            "no indexers configured; falling back to local test indexer"
        );
        let releases = LocalTestIndexer::default()
            .search(&query)
            .await
            .map_err(ApiError::from)?;
        let releases = apply_restrictions(&s, releases).await;
        let releases = apply_blacklist(&s, releases).await;
        let releases = apply_profile(releases, q.profile.as_deref(), q.strict);
        let releases = apply_release_profiles(&s, releases).await;
        return Ok(Json(releases));
    }

    let selected = select_indexers(&configured, q.indexer.as_deref());
    if selected.is_empty() {
        tracing::warn!(
            query = %query,
            indexer = ?q.indexer,
            "search selected no configured indexers"
        );
        return Ok(Json(Vec::new()));
    }

    tracing::info!(
        query = %query,
        indexer = ?q.indexer,
        count = selected.len(),
        "searching configured indexers"
    );
    let mut releases = Vec::new();
    for cfg in selected {
        let client = indexers::build_indexer(&cfg);
        match client.search(&query).await {
            Ok(mut found) => {
                tracing::debug!(indexer = %cfg.name, count = found.len(), "indexer returned releases");
                releases.append(&mut found);
            }
            Err(err) => {
                tracing::warn!(indexer = %cfg.name, error = %err, "indexer search failed");
            }
        }
    }
    if releases.is_empty() {
        tracing::info!(
            query = %query,
            "configured indexers returned nothing; falling back to local test indexer"
        );
        releases = LocalTestIndexer::default()
            .search(&query)
            .await
            .map_err(ApiError::from)?;
    }
    let releases = apply_restrictions(&s, releases).await;
    let releases = apply_blacklist(&s, releases).await;
    let releases = apply_profile(releases, q.profile.as_deref(), q.strict);
    let releases = apply_release_profiles(&s, releases).await;
    Ok(Json(releases))
}

#[cfg(feature = "arr")]
fn select_indexers(configs: &[IndexerConfig], selected: Option<&str>) -> Vec<IndexerConfig> {
    let Some(selected) = selected.map(str::trim).filter(|s| !s.is_empty()) else {
        return configs.to_vec();
    };
    let mut matches: Vec<IndexerConfig> = configs
        .iter()
        .filter(|cfg| {
            cfg.name.eq_ignore_ascii_case(selected)
                || cfg.kind.as_str().eq_ignore_ascii_case(selected)
        })
        .cloned()
        .collect();
    if matches.is_empty()
        && let Some(index) = indexer_position(configs, selected)
    {
        matches.push(configs[index].clone());
    }
    matches
}

/// Accept a name, a 1-based numeric id, or a 0-based list index.
#[cfg(feature = "arr")]
fn indexer_position(configs: &[IndexerConfig], id: &str) -> Option<usize> {
    if let Some(pos) = configs.iter().position(|cfg| cfg.name == id) {
        return Some(pos);
    }
    let numeric = id.parse::<usize>().ok()?;
    if numeric == 0 {
        return (!configs.is_empty()).then_some(0);
    }
    configs
        .get(numeric - 1)
        .map(|_| numeric - 1)
        .or_else(|| configs.get(numeric).map(|_| numeric))
}

#[derive(Deserialize)]
pub(crate) struct MetadataSearchQuery {
    q: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct MatchRequest {
    filename: String,
}

#[cfg(feature = "media")]
#[derive(Serialize)]
pub(crate) struct ScoredMatch {
    confidence: f32,
    candidate: SearchCandidate,
}

#[cfg(feature = "media")]
impl From<&Match> for ScoredMatch {
    fn from(scored: &Match) -> Self {
        Self {
            confidence: scored.confidence,
            candidate: scored.candidate.clone(),
        }
    }
}

#[cfg(feature = "media")]
/// A confirmation row returned by the match endpoint after it is persisted.
#[derive(Serialize)]
pub(crate) struct ConfirmationMatch {
    id: i64,
    filename: String,
    kind: String,
    confidence: f32,
    query: MatchQuery,
    best: ScoredMatch,
    alternatives: Vec<ScoredMatch>,
}

#[cfg(feature = "media")]
/// JSON shape of [`MatchOutcome`] with the persisted confirmation id added.
#[derive(Serialize)]
pub(crate) struct MatchResponse {
    auto: Vec<ScoredMatch>,
    needs_confirmation: Vec<ConfirmationMatch>,
    unmatched: Vec<MatchQuery>,
}

#[derive(Serialize)]
pub(crate) struct ConfirmationRow {
    id: i64,
    filename: String,
    kind: String,
    candidate_json: String,
    confidence: f32,
    created_at: String,
}

/// A media request, from `pending` through `approved`, `declined`, or `available`.
#[derive(Serialize)]
pub(crate) struct RequestRow {
    id: i64,
    title: String,
    year: Option<i32>,
    kind: String,
    season: Option<i64>,
    episode: Option<i64>,
    status: String,
    requested_by: String,
    created_at: String,
    updated_at: String,
    /// The quality profile the request asked for, when it named one.
    quality_profile_id: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct RequestReq {
    #[serde(default)]
    title: String,
    #[serde(default)]
    year: Option<i32>,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    requested_by: Option<String>,
    #[serde(default)]
    season: Option<i64>,
    #[serde(default)]
    episode: Option<i64>,
    #[serde(default, alias = "qualityProfileId")]
    quality_profile_id: Option<String>,
}

impl RequestReq {
    fn validate(self) -> Result<NewRequest, ApiError> {
        let title = self.title.trim().to_string();
        if title.is_empty() {
            return Err(ApiError::bad_request("request title is required"));
        }
        let kind = self.kind.trim().to_ascii_lowercase();
        if kind != "movie" && kind != "series" {
            return Err(ApiError::bad_request(
                "request kind must be movie or series",
            ));
        }
        let requested_by = self
            .requested_by
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "anonymous".to_string());
        let quality_profile_id = self
            .quality_profile_id
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        Ok(NewRequest {
            title,
            year: self.year,
            kind,
            season: self.season,
            episode: self.episode,
            requested_by,
            quality_profile_id,
        })
    }
}

pub(crate) struct NewRequest {
    title: String,
    year: Option<i32>,
    kind: String,
    season: Option<i64>,
    episode: Option<i64>,
    requested_by: String,
    quality_profile_id: Option<String>,
}

#[cfg(feature = "media")]
fn tmdb(state: &AppState) -> Result<Arc<TmdbProvider>, ApiError> {
    state.tmdb.read().unwrap().clone().ok_or_else(|| {
        ApiError::service_unavailable("TMDB is not connected; add an API key in Settings > General")
    })
}

#[cfg(feature = "media")]
pub(crate) fn tvdb(state: &AppState) -> Result<Arc<crate::media::tvdb::TvdbProvider>, ApiError> {
    state.tvdb.read().unwrap().clone().ok_or_else(|| {
        ApiError::service_unavailable("TVDB is not connected; add an API key in Settings > General")
    })
}

fn db_pool(state: &AppState) -> Result<&SqlitePool, ApiError> {
    state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::service_unavailable("database is not configured"))
}
#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
        }
    }

    fn not_found(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: message.into(),
        }
    }

    fn conflict(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            message: message.into(),
        }
    }

    #[cfg_attr(not(feature = "arr"), allow(dead_code))]
    pub(crate) fn forbidden(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            message: message.into(),
        }
    }

    #[cfg(feature = "arr")]
    fn unauthorized(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            message: message.into(),
        }
    }

    fn bad_gateway(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_GATEWAY,
            message: message.into(),
        }
    }

    fn service_unavailable(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: message.into(),
        }
    }

    fn too_many_requests(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::TOO_MANY_REQUESTS,
            message: message.into(),
        }
    }
}

/// Reject the request unless its resolved identity (see [`crate::auth::CurrentUser`])
/// is admin. A request with no resolved identity at all (no reverse-proxy
/// headers, bearer token, or API key) passes, matching how installs that
/// have not configured authentication already behave for every other
/// endpoint.
fn require_admin(user: Option<&crate::auth::CurrentUser>) -> Result<(), ApiError> {
    match user {
        Some(user) if !user.is_admin() => Err(ApiError::forbidden("admin role required")),
        _ => Ok(()),
    }
}

#[cfg(feature = "media")]
impl From<MetadataError> for ApiError {
    fn from(error: MetadataError) -> Self {
        let status = if matches!(&error, MetadataError::MissingApiKey) {
            StatusCode::SERVICE_UNAVAILABLE
        } else {
            StatusCode::BAD_GATEWAY
        };
        Self {
            status,
            message: error.to_string(),
        }
    }
}

impl From<Error> for ApiError {
    fn from(err: Error) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: err.to_string(),
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({"error": self.message}))).into_response()
    }
}

fn db_error(err: sqlx::Error) -> Error {
    Error::Db(err.to_string())
}

#[cfg(feature = "arr")]
pub async fn load_indexers(db: &SqlitePool) -> Result<Vec<IndexerConfig>, Error> {
    let rows = sqlx::query("SELECT name, kind, url, api_key, categories FROM indexers ORDER BY id")
        .fetch_all(db)
        .await
        .map_err(db_error)?;

    let mut configs = Vec::with_capacity(rows.len());
    for row in rows {
        let name: String = row.try_get("name").map_err(db_error)?;
        let kind_raw: String = row.try_get("kind").map_err(db_error)?;
        let kind = kind_raw.parse().unwrap_or_else(|_| {
            tracing::warn!(indexer = %name, kind = %kind_raw, "unknown indexer kind in database");
            IndexerKind::Torznab
        });
        let url: String = row.try_get("url").map_err(db_error)?;
        let api_key: Option<String> = row.try_get("api_key").map_err(db_error)?;
        let categories_raw: String = row
            .try_get("categories")
            .unwrap_or_else(|_| "[]".to_string());
        let categories = parse_categories(&categories_raw);
        configs.push(IndexerConfig {
            name,
            kind,
            url,
            api_key,
            categories,
        });
    }
    Ok(configs)
}

#[cfg(feature = "arr")]
pub async fn load_download_clients(db: &SqlitePool) -> Result<Vec<DownloadClientCfg>, Error> {
    let rows =
        sqlx::query("SELECT id, kind, name, url, username, password, save_path, category, tags, proxy_token FROM download_clients ORDER BY id")
            .fetch_all(db)
            .await
            .map_err(db_error)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(DownloadClientCfg {
            id: row.try_get::<i64, _>("id").ok(),
            kind: row.try_get("kind").map_err(db_error)?,
            name: row.try_get("name").map_err(db_error)?,
            url: row.try_get("url").map_err(db_error)?,
            username: row.try_get("username").ok().flatten(),
            password: row.try_get("password").ok().flatten(),
            save_path: row.try_get::<Option<String>, _>("save_path").ok().flatten(),
            category: row.try_get::<Option<String>, _>("category").ok().flatten(),
            tags: row.try_get::<Option<String>, _>("tags").ok().flatten(),
            proxy_token: row
                .try_get::<Option<String>, _>("proxy_token")
                .ok()
                .flatten(),
        });
    }
    Ok(out)
}

/// Generate a fresh per-download-client proxy token. Plaintext, the same
/// convention as `onr_<uuid>` API keys in `api::users::create_api_key`: this
/// codebase does not hash bearer-style tokens, it just keeps them out of any
/// response but the one that creates them.
#[cfg(feature = "arr")]
fn generate_proxy_token() -> String {
    format!("dct_{}", uuid::Uuid::new_v4().simple())
}

fn parse_categories(raw: &str) -> Vec<i32> {
    if let Ok(categories) = serde_json::from_str(raw) {
        return categories;
    }
    raw.split(',')
        .filter_map(|part| part.trim().parse().ok())
        .collect()
}

#[cfg(feature = "arr")]
pub async fn insert_indexer(db: &SqlitePool, cfg: &IndexerConfig) -> Result<(), ApiError> {
    let categories = serde_json::to_string(&cfg.categories)
        .map_err(|e| ApiError::from(Error::Other(e.to_string())))?;
    sqlx::query(
        "INSERT INTO indexers (name, kind, url, api_key, categories) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&cfg.name)
    .bind(cfg.kind.as_str())
    .bind(&cfg.url)
    .bind(&cfg.api_key)
    .bind(categories)
    .execute(db)
    .await
    .map_err(|e| ApiError::from(db_error(e)))?;
    Ok(())
}

#[cfg(feature = "arr")]
#[cfg(feature = "arr")]
async fn delete_indexer_row(db: &SqlitePool, cfg: &IndexerConfig) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM indexers WHERE name = ? AND kind = ? AND url = ?")
        .bind(&cfg.name)
        .bind(cfg.kind.as_str())
        .bind(&cfg.url)
        .execute(db)
        .await
        .map_err(|e| ApiError::from(db_error(e)))?;
    Ok(())
}

#[cfg(feature = "arr")]
async fn list_downloads(State(s): State<AppState>) -> Json<serde_json::Value> {
    let client = s.download_client.lock().unwrap().clone();
    if let Some(client) = client
        && let Ok(torrents) = client.list().await
    {
        let rows: Vec<serde_json::Value> = torrents
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "progress": t.progress,
                    "state": format!("{:?}", t.state),
                    "eta": t.eta,
                    "size": t.size,
                    "hash": t.hash,
                    "ratio": t.ratio,
                    "dlspeed": t.dlspeed,
                    "seeds": t.seeds,
                    "added_on": t.added_on,
                })
            })
            .collect();
        return Json(json!(rows));
    }
    let v = s.downloads.lock().unwrap().clone();
    Json(json!(v))
}

/// The configured download client, or `503` when none is set up.
#[cfg(feature = "arr")]
fn download_client(s: &AppState) -> Result<Arc<crate::download::QBittorrentClient>, ApiError> {
    s.download_client.lock().unwrap().clone().ok_or_else(|| {
        ApiError::service_unavailable("No download client is connected; add one in Settings")
    })
}

#[cfg(feature = "arr")]
async fn pause_download(
    State(s): State<AppState>,
    Path(hash): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let client = download_client(&s)?;
    client.pause(&hash).await.map_err(ApiError::from)?;
    Ok(Json(json!({"status": "paused"})))
}

#[cfg(feature = "arr")]
async fn resume_download(
    State(s): State<AppState>,
    Path(hash): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let client = download_client(&s)?;
    client.resume(&hash).await.map_err(ApiError::from)?;
    Ok(Json(json!({"status": "resumed"})))
}

/// `DELETE /api/v1/downloads/{hash}?files=true` also removes the downloaded files.
#[cfg(feature = "arr")]
async fn delete_download(
    State(s): State<AppState>,
    Path(hash): Path<String>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let files = params
        .get("files")
        .is_some_and(|value| value == "true" || value == "1");
    let client = download_client(&s)?;
    client.remove(&hash, files).await.map_err(ApiError::from)?;
    Ok(Json(json!({"status": "removed", "files": files})))
}

#[cfg(feature = "arr")]
async fn add_download(
    State(s): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let url = match &body {
        serde_json::Value::String(u) => u.clone(),
        serde_json::Value::Object(m) => m
            .get("url")
            .or_else(|| m.get("downloadUrl"))
            .or_else(|| m.get("magnet"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        _ => String::new(),
    };
    if url.is_empty() {
        return Err(ApiError::bad_request("download URL is required"));
    }
    let selected = body
        .get("client")
        .or_else(|| body.get("downloadClient"))
        .and_then(|v| v.as_str())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());
    let client: Arc<dyn DownloadClient> = if let Some(name) = &selected {
        let cfg = s
            .download_client_cfgs
            .lock()
            .unwrap()
            .iter()
            .find(|cfg| cfg.name.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or_else(|| ApiError::bad_request(format!("unknown download client: {name}")))?;
        if cfg.kind.eq_ignore_ascii_case("transmission") {
            Arc::new(crate::download::transmission::TransmissionClient::new(
                cfg.url,
                cfg.username,
                cfg.password,
            ))
        } else if cfg.kind.eq_ignore_ascii_case("deluge") {
            Arc::new(crate::download::deluge::DelugeClient::new(
                cfg.url,
                cfg.password.unwrap_or_default(),
            ))
        } else if cfg.kind.eq_ignore_ascii_case("sabnzbd") {
            Arc::new(crate::download::sabnzbd::SabnzbdClient::new(
                cfg.url,
                cfg.password.unwrap_or_default(),
            ))
        } else if cfg.kind.eq_ignore_ascii_case("nzbget") {
            Arc::new(crate::download::nzbget::NzbgetClient::new(
                cfg.url,
                cfg.username.unwrap_or_default(),
                cfg.password.unwrap_or_default(),
            ))
        } else {
            Arc::new(crate::download::QBittorrentClient::with_paths(
                cfg.url,
                cfg.username.unwrap_or_default(),
                cfg.password.unwrap_or_default(),
                cfg.save_path,
                cfg.category,
                cfg.tags,
            ))
        }
    } else {
        s.download_client.lock().unwrap().clone().ok_or_else(|| {
            ApiError::bad_request("no download client configured; add one in Settings")
        })?
    };
    let title = body
        .get("title")
        .and_then(|t| t.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| redact_url(&url));
    let release = crate::download::pipeline::Release {
        url: &url,
        title: &title,
        request_id: None,
        item_id: None,
    };
    let hash = grab_release(&s, client.as_ref(), release)
        .await?
        .unwrap_or_default();
    s.downloads.lock().unwrap().push(url.clone());
    Ok(Json(
        json!({ "ok": true, "hash": hash, "client": selected }),
    ))
}

// ---- download clients ----

#[derive(Deserialize)]
pub(crate) struct DownloadClientReq {
    kind: Option<String>,
    name: String,
    url: String,
    username: Option<String>,
    password: Option<String>,
    save_path: Option<String>,
    category: Option<String>,
    tags: Option<String>,
}

#[cfg(feature = "arr")]
async fn list_download_clients(State(s): State<AppState>) -> Json<Vec<serde_json::Value>> {
    let cfgs = s.download_client_cfgs.lock().unwrap().clone();
    let _ = s;
    Json(
        cfgs.iter()
            .map(|c| {
                json!({
                    "kind": c.kind,
                    "name": c.name,
                    "url": c.url,
                    "username": c.username,
                    "has_password": c.password.is_some(),
                    "category": c.category,
                    "tags": c.tags,
                })
            })
            .collect(),
    )
}

#[cfg(feature = "arr")]
async fn add_download_client(
    State(s): State<AppState>,
    Json(req): Json<DownloadClientReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if req.name.trim().is_empty() || req.url.trim().is_empty() {
        return Err(ApiError::bad_request("name and url are required"));
    }
    let name = req.name.trim().to_string();
    // Keep the existing token when the same client is edited, so a tool that
    // already holds it keeps working. A new client gets a fresh one.
    let existing = s
        .download_client_cfgs
        .lock()
        .unwrap()
        .iter()
        .find(|c| c.name == name)
        .cloned();
    let proxy_token = existing
        .as_ref()
        .and_then(|c| c.proxy_token.clone())
        .unwrap_or_else(generate_proxy_token);
    // The admin form resends the whole client but never receives the stored
    // password, so an empty field keeps the current value. The same applies to
    // `save_path` and `kind`.
    let kind = req
        .kind
        .filter(|k| !k.is_empty())
        .or_else(|| existing.as_ref().map(|c| c.kind.clone()))
        .unwrap_or_else(|| "qbittorrent".to_string());
    let password = req
        .password
        .filter(|p| !p.is_empty())
        .or_else(|| existing.as_ref().and_then(|c| c.password.clone()));
    let save_path = req
        .save_path
        .filter(|p| !p.is_empty())
        .or_else(|| existing.as_ref().and_then(|c| c.save_path.clone()));
    let cfg = DownloadClientCfg {
        id: existing.as_ref().and_then(|c| c.id),
        kind,
        name,
        url: req.url.trim().to_string(),
        username: req.username,
        password,
        save_path,
        category: req.category,
        tags: req.tags,
        proxy_token: Some(proxy_token.clone()),
    };
    {
        let mut cfgs = s.download_client_cfgs.lock().unwrap();
        if let Some(pos) = cfgs.iter().position(|c| c.name == cfg.name) {
            cfgs[pos] = cfg.clone();
        } else {
            cfgs.push(cfg.clone());
        }
    }

    // Re-issued on every create/edit, like the rest of this row: `add_download_client`
    // always deletes then re-inserts, so there is no separate "edit" path to keep an
    // old token across. Exposed once, in this response only (never echoed back by
    // `list_download_clients`), the same "never echo back a key" pattern as API keys
    // (`src/api/users.rs::create_api_key`).
    #[cfg(feature = "webhooks_in")]
    let webhook_token = crate::features::enabled("webhooks_in")
        .then(|| format!("whk_{}", uuid::Uuid::new_v4().simple()));
    #[cfg(not(feature = "webhooks_in"))]
    let webhook_token: Option<String> = None;

    if let Some(db) = &s.db {
        let _ = sqlx::query("DELETE FROM download_clients WHERE name = ?")
            .bind(&cfg.name)
            .execute(db)
            .await;
        let _ = sqlx::query(
            "INSERT INTO download_clients (kind, name, url, username, password, save_path, category, tags, webhook_token, proxy_token) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&cfg.kind)
        .bind(&cfg.name)
        .bind(&cfg.url)
        .bind(&cfg.username)
        .bind(&cfg.password)
        .bind(&cfg.save_path)
        .bind(&cfg.category)
        .bind(&cfg.tags)
        .bind(&webhook_token)
        .bind(&cfg.proxy_token)
        .execute(db)
        .await;
        // Reload so the in-memory cfg carries the row id the proxy route needs.
        if let Ok(loaded) = load_download_clients(db).await {
            *s.download_client_cfgs.lock().unwrap() = loaded;
        }
    }
    if cfg.kind == "qbittorrent" {
        let password = cfg.password.clone().unwrap_or_default();
        let username = cfg.username.clone().unwrap_or_default();
        let client = crate::download::QBittorrentClient::with_paths(
            cfg.url.clone(),
            username,
            password,
            cfg.save_path.clone(),
            cfg.category.clone(),
            cfg.tags.clone(),
        );
        *s.download_client.lock().unwrap() = Some(Arc::new(client));
    }
    let mut body = json!({"ok": true, "name": cfg.name});
    if let Some(token) = webhook_token {
        body["webhook_token"] = json!(token);
    }
    // The proxy token is returned here and only here; list and debug never echo it.
    body["proxy_token"] = json!(cfg.proxy_token);
    body["proxy_url"] = json!(format!(
        "/api/v1/download-clients/{}/proxy/",
        cfg.id.unwrap_or_default()
    ));
    Ok(Json(body))
}

#[cfg(feature = "arr")]
async fn delete_download_client(
    State(s): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let (removed, first) = {
        let mut cfgs = s.download_client_cfgs.lock().unwrap();
        let before = cfgs.len();
        cfgs.retain(|cfg| !cfg.name.eq_ignore_ascii_case(&name));
        (before != cfgs.len(), cfgs.first().cloned())
    };
    if let Some(db) = &s.db {
        let _ = sqlx::query("DELETE FROM download_clients WHERE name = ?")
            .bind(&name)
            .execute(db)
            .await;
    }
    if let Some(cfg) = first {
        let client = crate::download::QBittorrentClient::with_paths(
            cfg.url,
            cfg.username.unwrap_or_default(),
            cfg.password.unwrap_or_default(),
            cfg.save_path,
            cfg.category,
            cfg.tags,
        );
        *s.download_client.lock().unwrap() = Some(Arc::new(client));
    } else {
        *s.download_client.lock().unwrap() = None;
    }
    if !removed {
        return Err(ApiError::not_found(format!(
            "download client not found: {name}"
        )));
    }
    Ok(Json(json!({"ok": true, "name": name})))
}

#[cfg(feature = "arr")]
async fn test_download_client(
    State(s): State<AppState>,
    Json(req): Json<DownloadClientReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let kind = req.kind.as_deref().unwrap_or("qbittorrent");
    // The admin form never receives the stored password or username, so an
    // empty field falls back to the saved client with the same name.
    let existing = s
        .download_client_cfgs
        .lock()
        .unwrap()
        .iter()
        .find(|c| c.name == req.name.trim())
        .cloned();
    let username = req
        .username
        .filter(|u| !u.is_empty())
        .or_else(|| existing.as_ref().and_then(|c| c.username.clone()));
    let password = req
        .password
        .filter(|p| !p.is_empty())
        .or_else(|| existing.as_ref().and_then(|c| c.password.clone()));
    if kind.eq_ignore_ascii_case("transmission") {
        let client = crate::download::transmission::TransmissionClient::new(
            req.url.trim().to_string(),
            username.clone(),
            password.clone(),
        );
        client.list().await.map_err(ApiError::from)?;
    } else if kind.eq_ignore_ascii_case("deluge") {
        let client = crate::download::deluge::DelugeClient::new(
            req.url.trim().to_string(),
            password.clone().unwrap_or_default(),
        );
        client.list().await.map_err(ApiError::from)?;
    } else if kind.eq_ignore_ascii_case("sabnzbd") {
        let client = crate::download::sabnzbd::SabnzbdClient::new(
            req.url.trim().to_string(),
            password.clone().unwrap_or_default(),
        );
        client.list().await.map_err(ApiError::from)?;
    } else if kind.eq_ignore_ascii_case("nzbget") {
        let client = crate::download::nzbget::NzbgetClient::new(
            req.url.trim().to_string(),
            username.clone().unwrap_or_default(),
            password.clone().unwrap_or_default(),
        );
        client.list().await.map_err(ApiError::from)?;
    } else {
        let client = crate::download::QBittorrentClient::new(
            req.url.trim().to_string(),
            username.clone().unwrap_or_default(),
            password.clone().unwrap_or_default(),
        );
        client.list().await.map_err(ApiError::from)?;
    }
    Ok(Json(json!({"ok": true})))
}

#[cfg(feature = "arr")]
async fn set_completed_downloads(
    State(s): State<AppState>,
    Json(path): Json<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let p = std::path::PathBuf::from(path.trim());
    if let Ok(pool) = db_pool(&s) {
        sqlx::query("INSERT INTO settings (key, value) VALUES ('completed_downloads', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
            .bind(p.to_string_lossy().to_string())
            .execute(pool)
            .await
            .map_err(|e| ApiError::bad_request(e.to_string()))?;
    }
    *s.completed_downloads.lock().unwrap() = Some(p.clone());
    Ok(Json(json!({"ok": true, "path": p})))
}

async fn list_tasks(State(s): State<AppState>) -> Json<serde_json::Value> {
    let Some(db) = &s.db else {
        return Json(json!([]));
    };
    let rows = sqlx::query(
        "SELECT id, started_at, finished_at, files_seen, files_changed, status FROM scan_runs ORDER BY id DESC LIMIT 20",
    )
    .fetch_all(db)
    .await
    .unwrap_or_default();
    let list: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64, _>("id"),
                "started_at": r.get::<String, _>("started_at"),
                "finished_at": r.try_get::<String, _>("finished_at").ok(),
                "files_seen": r.get::<i64, _>("files_seen"),
                "files_changed": r.get::<i64, _>("files_changed"),
                "status": r.get::<String, _>("status"),
            })
        })
        .collect();
    Json(json!(list))
}
