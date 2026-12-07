pub mod mcp;

pub mod system;
use system::*;

#[cfg(feature = "arr")]
#[cfg(feature = "arr")]
mod grabs;
#[cfg(feature = "arr")]
pub mod requests;
#[cfg(feature = "arr")]
#[cfg(feature = "arr")]
pub use grabs::spawn_pipeline;
#[cfg(feature = "arr")]
use grabs::*;
#[cfg(feature = "arr")]
use requests::*;

pub mod branding;
pub mod extras;
pub mod users;
use branding::*;
use extras::*;
use users::*;
#[cfg(feature = "arr")]
pub mod arr_compat;
#[cfg(feature = "arr")]
pub mod cutoff;
#[cfg(feature = "arr")]
pub mod release_settings;
#[cfg(feature = "arr")]
pub mod seerr;
#[cfg(feature = "arr")]
pub mod torrent_rules;
#[cfg(feature = "arr")]
use arr_compat::*;
#[cfg(feature = "arr")]
use cutoff::*;
#[cfg(feature = "arr")]
use release_settings::*;
#[cfg(feature = "arr")]
use seerr::*;
#[cfg(feature = "arr")]
use torrent_rules::*;
#[cfg(feature = "media")]
pub mod metadata;
#[cfg(feature = "media")]
use metadata::*;
#[cfg(feature = "media")]
pub mod playback;
#[cfg(feature = "media")]
use playback::*;
#[cfg(feature = "media")]
pub mod subtitles;
#[cfg(feature = "media")]
use subtitles::*;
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

use crate::auth::CurrentUser;
use crate::domain::Error;
#[cfg(feature = "arr")]
use crate::download::DownloadClient;
#[cfg(feature = "media")]
use crate::features;
#[cfg(feature = "arr")]
use crate::indexers::{self, Indexer, IndexerConfig, IndexerKind, LocalTestIndexer, Release};
#[cfg(feature = "media")]
use crate::media::matching::{
    CONFIRMATION_THRESHOLD, Match, MatchClass, MatchQuery, best_match, score,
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
            state.scan_roots = cfg.all_roots();
            if state.library_root.is_none() {
                state.library_root = cfg.roots.movies.clone();
            }
        } else {
            *state.roots.lock().unwrap() = cfg.roots.clone();
            state.config = Some(cfg.clone());
            state.scan_roots = cfg.all_roots();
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
    cfg.and_then(|cfg| {
        cfg.tmdb_api_key.clone().or_else(|| {
            cfg.downloads
                .qbittorrent
                .as_ref()
                .and_then(|q| q.tmdb_api_key.clone())
        })
    })
    .filter(|k| !k.trim().is_empty())
    .or_else(|| std::env::var("ONERARRT_TMDB_API_KEY").ok())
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
        .route("/api/v1/items", get(list_items))
        .route("/api/v1/items/latest", get(list_latest))
        .route("/api/v1/items/{id}", get(get_item).delete(delete_item))
        .route("/api/v1/items/{id}/monitor", post(set_monitor_mode))
        .route("/api/v1/items/{id}/nfo", get(read_nfo).post(write_nfo))
        .route("/api/v1/items/{id}/identify", post(identify_item))
        .route("/api/v1/items/{id}/profile", post(set_item_profile))
        .route("/api/v1/items/{id}/path", post(set_item_path))
        .route("/api/v1/items/{id}/move", post(move_item))
        .route(
            "/api/v1/items/{id}/genres",
            get(item_genres_list).post(add_item_genres),
        )
        .route("/api/v1/items/{id}/persons", post(add_item_persons))
        .route("/api/v1/genres", get(list_genres))
        .route("/api/v1/persons", get(list_persons))
        .route("/api/v1/items/{id}/subtitles", get(list_item_subtitles))
        .route(
            "/api/v1/items/{id}/playback",
            get(get_playback).post(set_playback),
        )
        .route("/api/v1/items/bulk", post(bulk_edit_items))
        .route("/api/v1/stats", get(stats))
        .route("/api/v1/search/all", get(search_all))
        .route("/api/v1/api-keys", get(list_api_keys).post(create_api_key))
        .route("/api/v1/users", get(list_users).post(create_user))
        .route("/api/v1/users/{id}/role", post(set_user_role))
        .route("/api/v1/users/{id}", delete(delete_user))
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
        .route(
            "/api/v1/release-profiles",
            get(list_release_profiles).post(add_release_profile),
        )
        .route(
            "/api/v1/release-profiles/{id}",
            delete(delete_release_profile),
        )
        .route(
            "/api/v1/collections",
            get(list_collections).post(create_collection),
        )
        .route("/api/v1/collections/{id}", delete(delete_collection))
        .route("/api/v1/collections/{id}/items", post(add_collection_item))
        .route("/api/v1/studios", get(list_studios).post(create_studio))
        .route("/api/v1/studios/{id}", delete(delete_studio))
        .route(
            "/api/v1/scheduled-tasks",
            get(list_scheduled_tasks).post(add_scheduled_task),
        )
        .route(
            "/api/v1/scheduled-tasks/{id}",
            delete(delete_scheduled_task),
        )
        .route("/api/v1/subtitles", get(list_subtitles))
        .route(
            "/api/v1/notifications",
            get(list_notifications).post(add_notification),
        )
        .route("/api/v1/notifications/{id}", delete(delete_notification))
        .route("/api/v1/wanted", get(list_wanted))
        .route("/api/v1/calendar", get(list_calendar))
        .route("/api/v1/issues", get(list_issues).post(create_issue))
        .route("/api/v1/history", get(list_history))
        .route(
            "/api/v1/exclusions",
            get(list_exclusions).post(add_exclusion),
        )
        .route("/api/v1/exclusions/{id}", delete(delete_exclusion))
        .route("/api/v1/tags", get(list_tags).post(create_tag))
        .route("/api/v1/tags/{id}", delete(delete_tag))
        .route(
            "/api/v1/items/{id}/tags",
            get(list_item_tags).post(add_item_tag),
        )
        .route("/api/v1/items/{id}/tags/{tag_id}", delete(remove_item_tag))
        .route("/api/v1/version", get(version))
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
        );

    #[cfg(feature = "plugins")]
    if crate::features::enabled(crate::features::PLUGINS) {
        router = router.route("/api/v1/plugins", get(list_plugins).post(set_plugin));
    }

    #[cfg(feature = "arr")]
    if features::enabled("arr") {
        router = router
            .route("/api/v1/indexers", get(list_indexers).post(add_indexer))
            .route("/api/v1/indexers/{id}", delete(delete_indexer))
            .route("/api/v1/indexers/test", post(test_indexer))
            .route("/api/v1/search", get(search))
            .route("/api/v1/profiles", get(list_profiles))
            .route("/api/v1/downloads", get(list_downloads).post(add_download))
            .route("/api/v1/import/scan", post(scan_imports))
            .route("/api/v1/grabs", get(list_grabs))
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
                "/api/v1/download-clients/{name}/health",
                get(download_client_health),
            )
            .route(
                "/api/v1/download-clients/{name}/torrents",
                get(download_client_torrents),
            )
            .route(
                "/api/v1/download-clients/{name}/tracker-stats",
                get(download_client_tracker_stats),
            )
            .route(
                "/api/v1/download-clients/{id}/proxy/{*path}",
                axum::routing::any(proxy_download_client),
            )
            .route(
                "/api/v1/download-clients/{name}",
                delete(delete_download_client),
            )
            .route(
                "/api/v1/download-clients/{name}/rss/feeds",
                get(list_qbittorrent_rss_feeds)
                    .post(add_qbittorrent_rss_feed)
                    .delete(remove_qbittorrent_rss_feed),
            )
            .route(
                "/api/v1/download-clients/{name}/rss/rules",
                get(list_qbittorrent_rss_rules)
                    .post(set_qbittorrent_rss_rule)
                    .delete(remove_qbittorrent_rss_rule),
            )
            .route("/api/v1/requests", get(list_requests).post(create_request))
            .route(
                "/api/v1/torrent-rules",
                get(list_torrent_rules).post(create_torrent_rule),
            )
            .route("/api/v1/torrent-rules/{id}", delete(delete_torrent_rule))
            .route("/api/v1/torrent-rules/{id}/run", post(run_torrent_rule))
            .route(
                "/api/v1/import-lists",
                get(list_import_lists).post(add_import_list),
            )
            .route("/api/v1/import-lists/{id}", delete(delete_import_list))
            .route("/api/v1/import-lists/{id}/sync", post(sync_import_list))
            .route("/api/v1/cutoff-unmet", get(cutoff_unmet))
            .route("/api/v3/movie", get(v3_movies))
            .route("/api/v3/series", get(v3_series))
            .route("/api/v3/queue", get(v3_queue))
            .route("/api/v3/history", get(v3_history))
            .route("/api/v3/calendar", get(v3_calendar))
            .route("/api/v3/wanted/missing", get(v3_wanted_missing))
            .route("/api/v3/system/status", get(v3_system_status))
            .route(
                "/api/v3/command",
                get(v3_command_list).post(v3_command_create),
            )
            .route("/api/v3/command/{id}", get(v3_command_get))
            .route("/api/v3/rootfolder", get(v3_rootfolder))
            .route("/api/v3/qualityprofile", get(v3_qualityprofile))
            .route("/api/v3/indexer", get(v3_indexer))
            .route("/api/v3/tag", get(v3_tag))
            .route("/api/v3/downloadclient", get(v3_downloadclient))
            .route("/api/v1/trash/preview", post(trash_preview))
            .route("/api/v1/trash/apply", post(trash_apply))
            .route("/api/v1/custom-formats", get(list_custom_formats))
            .route(
                "/api/v1/rss/sync",
                get(rss_sync_status).post(trigger_rss_sync),
            )
            .route("/api/v1/rss/config", post(set_rss_sync))
            .route("/api/v1/rss/releases", get(list_rss_releases))
            .route("/api/v1/rss/feeds", get(list_rss_feeds).post(add_rss_feed))
            .route("/api/v1/rss/feeds/{id}", delete(delete_rss_feed))
            .route("/api/v1/rss/feeds/{id}/sync", post(sync_rss_feed))
            .route(
                "/api/v1/push/targets",
                get(list_push_targets).post(add_push_target),
            )
            .route("/api/v1/push/targets/{id}", delete(delete_push_target))
            .route("/api/v1/push", post(push_release))
            .route("/api/v1/quality/explain", post(explain_score))
            .route("/api/v1/filters", get(list_filters).post(add_filter))
            .route("/api/v1/filters/{id}", delete(delete_filter))
            .route("/api/v1/filters/test", post(filter_test))
            .route(
                "/api/v1/trash/sources",
                get(list_trash_sources).post(add_trash_source),
            )
            .route("/api/v1/trash/sources/{id}", delete(delete_trash_source))
            .route("/api/v1/trash/sources/{id}/sync", post(sync_trash_source))
            .route(
                "/api/v1/automations",
                get(list_automations).post(add_automation),
            )
            .route("/api/v1/automations/{id}", delete(delete_automation))
            .route("/api/v1/automations/{id}/run", post(run_automation))
            .route(
                "/api/v1/crossseed",
                get(list_crossseeds).post(detect_crossseed),
            )
            .route("/api/v1/crossseed/{id}", delete(delete_crossseed))
            .route(
                "/api/v1/irc/networks",
                get(list_irc_networks).post(add_irc_network),
            )
            .route("/api/v1/irc/networks/{id}", delete(delete_irc_network))
            .route(
                "/api/v1/irc/announces",
                get(list_announces).post(ingest_announce),
            )
            .route("/api/v1/request", get(seerr_list).post(seerr_create))
            .route("/api/v1/request/count", get(seerr_count))
            .route("/api/v1/request/{id}", get(seerr_get))
            .route("/api/v1/request/{id}/approve", post(seerr_approve))
            .route("/api/v1/request/{id}/decline", post(seerr_decline))
            .route("/api/v1/issue", get(seerr_issues).post(seerr_create_issue))
            .route("/api/v1/issue/{id}/comment", post(seerr_add_comment))
            .route("/api/v1/issue/{id}/comments", get(seerr_comments))
            .route("/api/v1/media", get(seerr_media))
            .route("/api/v1/user/{id}/requests", get(seerr_user_requests))
            .route(
                "/api/v1/settings/requests",
                get(get_request_settings).post(save_request_settings),
            )
            .route(
                "/api/v1/delay-profiles",
                get(list_delay_profiles).post(add_delay_profile),
            )
            .route("/api/v1/delay-profiles/{id}", delete(delete_delay_profile))
            .route(
                "/api/v1/restrictions",
                get(list_restrictions).post(add_restriction),
            )
            .route("/api/v1/restrictions/{id}", delete(delete_restriction))
            .route("/api/v1/blacklist", get(list_blacklist).post(add_blacklist))
            .route("/api/v1/blacklist/{id}", delete(delete_blacklist))
            .route("/api/v1/items/{id}/upgrade", post(upgrade_item))
            .route("/api/v1/items/{id}/regrab", post(regrab_item))
            .route("/api/v1/requests/{id}/approve", post(approve_request))
            .route("/api/v1/requests/{id}/decline", post(decline_request))
            .route("/api/v1/requests/{id}", delete(delete_request))
            .route("/api/v1/debug/config", get(debug_config));
    }

    #[cfg(feature = "webhooks_in")]
    if features::enabled("webhooks_in") {
        router = router.route(
            "/api/v1/webhooks/download/{client_id}",
            post(download_webhook),
        );
    }

    #[cfg(feature = "media")]
    if features::enabled("media") {
        router = router
            .route("/api/v1/metadata/movie/search", get(metadata_movie_search))
            .route(
                "/api/v1/metadata/series/search",
                get(metadata_series_search),
            )
            .route("/api/v1/metadata/movie/{id}", get(metadata_movie))
            .route("/api/v1/metadata/series/{id}", get(metadata_series))
            .route(
                "/api/v1/metadata/series/{id}/season/{season}",
                get(metadata_season),
            )
            .route("/api/v1/metadata/match", post(metadata_match))
            .route("/api/v1/items/{id}/poster", get(item_poster))
            .route("/api/v1/items/{id}/missing-episodes", get(missing_episodes))
            .route("/api/v1/metadata/find", get(metadata_find))
            .route("/api/v1/metadata/tvdb/search", get(tvdb_search))
            .route("/api/v1/images", get(image_proxy))
            .route("/api/v1/discover", get(metadata_discover))
            .route("/api/v1/confirmations", get(list_confirmations))
            .route(
                "/api/v1/confirmations/{id}/accept",
                post(accept_confirmation),
            )
            .route(
                "/api/v1/confirmations/{id}/dismiss",
                post(dismiss_confirmation),
            )
            .route("/api/v1/confirmations/{id}", delete(delete_confirmation))
            .route("/api/v1/scan", post(scan_now))
            .route("/api/v1/rebuild-index", post(rebuild_index))
            .route("/api/v1/events", get(events))
            .route("/api/v1/roots", get(list_roots).post(save_roots))
            .route("/api/v1/system/hwaccel", get(hwaccel_capabilities))
            .route("/api/v1/system/encoders", get(encoder_capabilities))
            .route(
                "/api/v1/settings/metadata",
                get(get_metadata_settings).post(save_metadata_settings),
            )
            .route(
                "/api/v1/settings/transcode",
                get(get_transcode_settings).post(save_transcode_settings),
            )
            .route("/api/v1/items/add", post(add_item))
            .route("/api/v1/orphans", get(orphan_scan))
            .route("/api/v1/orphans/scan", post(orphan_scan))
            .route("/api/v1/import/manual", post(manual_import))
            .route(
                "/api/v1/naming-templates",
                get(get_naming_templates).post(set_naming_templates),
            )
            .route("/api/v1/watch", get(get_watch_state).post(set_watch_state))
            .route("/api/v1/import/failures", get(import_failures))
            .route("/api/v1/subtitles/search", get(subtitle_search))
            .route("/api/v1/subtitles/download", post(subtitle_download))
            .route("/api/v1/subtitles/upgrade", post(subtitle_upgrade))
            .route("/api/v1/subtitles/upgrade-all", post(subtitle_upgrade_all))
            .route("/api/v1/sync/manifest", get(sync_manifest))
            .route("/api/v1/items/{id}/download", get(download_item))
            .route("/api/v1/items/{id}/playback-info", get(playback_info))
            .route("/api/v1/items/{id}/media-info", get(media_info))
            .route("/api/v1/items/{id}/intro", get(item_intro))
            .route("/api/v1/items/{id}/stream", get(playback_stream))
            .route("/api/v1/items/{id}/master.m3u8", get(playback_master))
            .route("/api/v1/items/{id}/play-queue", get(play_queue))
            .route("/api/v1/items/{id}/tracks", get(item_tracks))
            .route("/api/v1/items/{id}/subtitles.vtt", get(item_subtitles))
            .route(
                "/api/v1/player-settings",
                get(get_player_settings).post(save_player_settings),
            )
            .route(
                "/api/v1/items/{id}/playback-session",
                post(create_playback_session),
            )
            .route(
                "/api/v1/playback/{session_id}/master.m3u8",
                get(session_master),
            )
            .route("/api/v1/playback/{session_id}/status", get(session_status))
            .route(
                "/api/v1/playback/{session_id}/position",
                post(session_position),
            )
            .route("/api/v1/playback/{session_id}/stop", post(session_stop))
            .route(
                "/api/v1/playback/{session_id}/{segment}",
                get(session_segment),
            )
            .route("/api/v1/items/{id}/transcode-status", get(playback_status))
            .route("/api/v1/items/{id}/transcode/stop", post(stop_transcode))
            .route("/api/v1/items/{id}/{segment}", get(playback_segment));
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
async fn list_profiles() -> Json<serde_json::Value> {
    let profiles = crate::quality::builtin_profiles().unwrap_or_default();
    let list: Vec<serde_json::Value> = profiles
        .iter()
        .map(|p| {
            json!({
                "name": p.name,
                "cutoff": p.cutoff.map(|q| q.to_string()),
                "qualities": p.allowed.iter().map(|q| q.to_string()).collect::<Vec<_>>(),
                "custom_formats": p.custom_formats.iter().map(|f| json!({"name": f.name, "score": f.score})).collect::<Vec<_>>(),
            })
        })
        .collect();
    Json(json!(list))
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
    let profile = crate::quality::builtin_profile("hd-1080p")
        .or_else(|_| {
            crate::quality::builtin_profiles()
                .ok()
                .and_then(|mut p| p.drain(..).next())
                .ok_or_else(|| crate::domain::Error::Other("no profile".into()))
        })
        .map_err(ApiError::from)?;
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
        Ok(NewRequest {
            title,
            year: self.year,
            kind,
            season: self.season,
            episode: self.episode,
            requested_by,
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
}

#[cfg(feature = "media")]
fn tmdb(state: &AppState) -> Result<Arc<TmdbProvider>, ApiError> {
    state.tmdb.read().unwrap().clone().ok_or_else(|| {
        ApiError::service_unavailable("TMDB is not connected; add an API key in Settings > General")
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

    #[cfg_attr(not(feature = "arr"), allow(dead_code))]
    pub(crate) fn forbidden(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            message: message.into(),
        }
    }

    #[cfg(feature = "webhooks_in")]
    fn unauthorized(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            message: message.into(),
        }
    }

    #[cfg(feature = "arr")]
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
#[cfg(feature = "arr")]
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
                })
            })
            .collect();
        return Json(json!(rows));
    }
    let v = s.downloads.lock().unwrap().clone();
    Json(json!(v))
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
    let cfg = DownloadClientCfg {
        id: existing.as_ref().and_then(|c| c.id),
        kind: req.kind.unwrap_or_else(|| "qbittorrent".to_string()),
        name,
        url: req.url.trim().to_string(),
        username: req.username,
        password: req.password,
        save_path: req.save_path,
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
    let webhook_token =
        features::enabled("webhooks_in").then(|| format!("whk_{}", uuid::Uuid::new_v4().simple()));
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
    State(_s): State<AppState>,
    Json(req): Json<DownloadClientReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let kind = req.kind.as_deref().unwrap_or("qbittorrent");
    if kind.eq_ignore_ascii_case("transmission") {
        let client = crate::download::transmission::TransmissionClient::new(
            req.url.trim().to_string(),
            req.username.clone(),
            req.password.clone(),
        );
        client.list().await.map_err(ApiError::from)?;
    } else if kind.eq_ignore_ascii_case("deluge") {
        let client = crate::download::deluge::DelugeClient::new(
            req.url.trim().to_string(),
            req.password.clone().unwrap_or_default(),
        );
        client.list().await.map_err(ApiError::from)?;
    } else if kind.eq_ignore_ascii_case("sabnzbd") {
        let client = crate::download::sabnzbd::SabnzbdClient::new(
            req.url.trim().to_string(),
            req.password.clone().unwrap_or_default(),
        );
        client.list().await.map_err(ApiError::from)?;
    } else if kind.eq_ignore_ascii_case("nzbget") {
        let client = crate::download::nzbget::NzbgetClient::new(
            req.url.trim().to_string(),
            req.username.clone().unwrap_or_default(),
            req.password.clone().unwrap_or_default(),
        );
        client.list().await.map_err(ApiError::from)?;
    } else {
        let client = crate::download::QBittorrentClient::new(
            req.url.trim().to_string(),
            req.username.clone().unwrap_or_default(),
            req.password.clone().unwrap_or_default(),
        );
        client.list().await.map_err(ApiError::from)?;
    }
    Ok(Json(json!({"ok": true})))
}

/// Look up a configured instance by name and build a fresh qBittorrent
/// client for it. Only qBittorrent instances support the read-only
/// dashboard (health, live torrent list, tracker stats); other client
/// kinds answer with a 400 explaining that.
#[cfg(feature = "arr")]
fn qbit_client_by_name(
    s: &AppState,
    name: &str,
) -> Result<crate::download::QBittorrentClient, ApiError> {
    let cfg = s
        .download_client_cfgs
        .lock()
        .unwrap()
        .iter()
        .find(|cfg| cfg.name.eq_ignore_ascii_case(name))
        .cloned()
        .ok_or_else(|| ApiError::not_found(format!("download client not found: {name}")))?;
    if !cfg.kind.eq_ignore_ascii_case("qbittorrent") {
        return Err(ApiError::bad_request(format!(
            "the {} instance is a {} client; health, torrents and tracker-stats are qBittorrent-only",
            cfg.name, cfg.kind
        )));
    }
    Ok(crate::download::QBittorrentClient::with_paths(
        cfg.url,
        cfg.username.unwrap_or_default(),
        cfg.password.unwrap_or_default(),
        cfg.save_path,
        cfg.category,
        cfg.tags,
    ))
}

/// `GET /api/v1/download-clients/{name}/health`: one configured instance's
/// live reachability, version, and global transfer speed.
#[cfg(feature = "arr")]
async fn download_client_health(
    State(s): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let client = qbit_client_by_name(&s, &name)?;
    let health = client.health().await;
    Ok(Json(json!({
        "name": name,
        "reachable": health.reachable,
        "app_version": health.app_version,
        "webapi_version": health.webapi_version,
        "dl_speed": health.dl_speed,
        "up_speed": health.up_speed,
        "error": health.error,
    })))
}

/// `GET /api/v1/download-clients/{name}/torrents`: that instance's live
/// torrent list. Admin-role only (see [`require_admin`]).
#[cfg(feature = "arr")]
async fn download_client_torrents(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::Extension<crate::auth::CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    let client = qbit_client_by_name(&s, &name)?;
    let torrents = client.list_detailed().await.map_err(ApiError::from)?;
    let rows: Vec<serde_json::Value> = torrents
        .iter()
        .map(|t| {
            json!({
                "hash": t.hash,
                "name": t.name,
                "state": t.state,
                "progress": t.progress,
                "ratio": t.ratio,
                "size": t.size,
                "dlspeed": t.dlspeed,
                "upspeed": t.upspeed,
            })
        })
        .collect();
    Ok(Json(json!({ "name": name, "torrents": rows })))
}

/// `GET /api/v1/download-clients/{name}/tracker-stats`: aggregate
/// per-tracker counts, size and average ratio across that instance's
/// torrents. Admin-role only (see [`require_admin`]).
#[cfg(feature = "arr")]
async fn download_client_tracker_stats(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::Extension<crate::auth::CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    let client = qbit_client_by_name(&s, &name)?;
    let stats = client.tracker_stats().await.map_err(ApiError::from)?;
    let rows: Vec<serde_json::Value> = stats
        .iter()
        .map(|t| {
            json!({
                "host": t.host,
                "torrents": t.torrents,
                "size": t.size,
                "average_ratio": t.average_ratio,
            })
        })
        .collect();
    Ok(Json(json!({ "name": name, "trackers": rows })))
}

// ---- qBittorrent RSS feeds and auto-download rules ----
//
// These proxy qBittorrent's own RSS reader (`rss/*` Web API v2 endpoints),
// not onerarrt's generic `rss_feeds` table. Every handler resolves the named
// download client, rejects non-qBittorrent kinds, and requires admin.

#[cfg(feature = "arr")]
async fn list_qbittorrent_rss_feeds(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::extract::Extension<crate::auth::CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    let client = qbit_client_by_name(&s, &name)?;
    let feeds = client.rss_items().await.map_err(ApiError::from)?;
    Ok(Json(json!(feeds)))
}

#[cfg(feature = "arr")]
#[derive(Deserialize)]
pub(crate) struct RssAddFeedReq {
    url: String,
    #[serde(default)]
    path: Option<String>,
}

#[cfg(feature = "arr")]
async fn add_qbittorrent_rss_feed(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::extract::Extension<crate::auth::CurrentUser>>,
    Json(req): Json<RssAddFeedReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    if req.url.trim().is_empty() {
        return Err(ApiError::bad_request("url is required"));
    }
    let client = qbit_client_by_name(&s, &name)?;
    client
        .rss_add_feed(req.url.trim(), req.path.as_deref())
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(json!({"ok": true}))))
}

#[cfg(feature = "arr")]
#[derive(Deserialize)]
pub(crate) struct RssRemoveItemReq {
    path: String,
}

#[cfg(feature = "arr")]
async fn remove_qbittorrent_rss_feed(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::extract::Extension<crate::auth::CurrentUser>>,
    Json(req): Json<RssRemoveItemReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    if req.path.trim().is_empty() {
        return Err(ApiError::bad_request("path is required"));
    }
    let client = qbit_client_by_name(&s, &name)?;
    client
        .rss_remove_item(req.path.trim())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(json!({"ok": true})))
}

#[cfg(feature = "arr")]
async fn list_qbittorrent_rss_rules(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::extract::Extension<crate::auth::CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    let client = qbit_client_by_name(&s, &name)?;
    let rules = client.rss_rules().await.map_err(ApiError::from)?;
    let items: Vec<serde_json::Value> = rules
        .into_iter()
        .map(|(rule_name, rule)| json!({"name": rule_name, "rule": rule}))
        .collect();
    Ok(Json(json!(items)))
}

#[cfg(feature = "arr")]
#[derive(Deserialize)]
pub(crate) struct RssSetRuleReq {
    name: String,
    #[serde(default)]
    rule: crate::download::RssRule,
}

#[cfg(feature = "arr")]
async fn set_qbittorrent_rss_rule(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::extract::Extension<crate::auth::CurrentUser>>,
    Json(req): Json<RssSetRuleReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let client = qbit_client_by_name(&s, &name)?;
    client
        .rss_set_rule(req.name.trim(), &req.rule)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(json!({"ok": true, "name": req.name})))
}

#[cfg(feature = "arr")]
#[derive(Deserialize)]
pub(crate) struct RssRemoveRuleReq {
    name: String,
}

#[cfg(feature = "arr")]
async fn remove_qbittorrent_rss_rule(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::extract::Extension<crate::auth::CurrentUser>>,
    Json(req): Json<RssRemoveRuleReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let client = qbit_client_by_name(&s, &name)?;
    client
        .rss_remove_rule(req.name.trim())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(json!({"ok": true, "name": req.name})))
}

/// Reverse proxy in front of a download client, so another tool can reach it
/// without the real credentials. The caller proves it may use this instance
/// with that instance's `proxy_token`; onerarrt logs in with the stored
/// credentials and copies the upstream response back.
#[cfg(feature = "arr")]
async fn proxy_download_client(
    State(s): State<AppState>,
    Path((id, path)): Path<(i64, String)>,
    Query(query): Query<Vec<(String, String)>>,
    headers: axum::http::HeaderMap,
    method: axum::http::Method,
    body: axum::body::Bytes,
) -> Result<Response, ApiError> {
    let cfg = s
        .download_client_cfgs
        .lock()
        .unwrap()
        .iter()
        .find(|c| c.id == Some(id))
        .cloned()
        .ok_or_else(|| ApiError::not_found("download client not found"))?;

    let presented = headers
        .get("x-proxy-token")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .or_else(|| {
            query
                .iter()
                .find(|(k, _)| k == "token")
                .map(|(_, v)| v.clone())
        })
        .unwrap_or_default();
    let expected = cfg.proxy_token.clone().unwrap_or_default();
    // Reject an empty token on either side: an unset token must never match.
    if expected.is_empty() || presented.is_empty() || presented != expected {
        return Err(ApiError::unauthorized("invalid proxy token"));
    }

    // Reject traversal before touching the upstream URL.
    if path.split('/').any(|seg| seg == "..") {
        return Err(ApiError::bad_request("invalid proxy path"));
    }

    let mut target = format!("{}/{}", cfg.url.trim_end_matches('/'), path);
    if !query.is_empty() {
        let qs = query
            .iter()
            .filter(|(k, _)| k != "token")
            .map(|(k, v)| format!("{}={}", urlencode(k), urlencode(v)))
            .collect::<Vec<_>>()
            .join("&");
        if !qs.is_empty() {
            target.push('?');
            target.push_str(&qs);
        }
    }

    let client = crate::download::QBittorrentClient::with_paths(
        cfg.url.clone(),
        cfg.username.clone().unwrap_or_default(),
        cfg.password.clone().unwrap_or_default(),
        cfg.save_path.clone(),
        cfg.category.clone(),
        cfg.tags.clone(),
    );
    let cookie = client
        .session_cookie_value()
        .await
        .map_err(ApiError::from)?;

    let mut req = reqwest::Client::new()
        .request(method, &target)
        .header(reqwest::header::COOKIE, cookie);
    if let Some(ct) = headers.get(axum::http::header::CONTENT_TYPE) {
        req = req.header(reqwest::header::CONTENT_TYPE, ct.as_bytes());
    }
    if !body.is_empty() {
        req = req.body(body.to_vec());
    }
    let upstream = req
        .send()
        .await
        .map_err(|e| ApiError::bad_gateway(format!("download client proxy request failed: {e}")))?;

    let status =
        StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let content_type = upstream
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = upstream.bytes().await.map_err(|e| {
        ApiError::bad_gateway(format!("download client proxy response failed: {e}"))
    })?;

    let mut response = Response::new(axum::body::Body::from(bytes));
    *response.status_mut() = status;
    if let Some(ct) = content_type
        && let Ok(value) = axum::http::HeaderValue::from_str(&ct)
    {
        response
            .headers_mut()
            .insert(axum::http::header::CONTENT_TYPE, value);
    }
    Ok(response)
}

/// Percent-encode a query component, keeping only unreserved characters.
#[cfg(feature = "arr")]
fn urlencode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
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

/// Library rows with what a viewer needs beside the file: resume position, watched
/// flag and, for episodes, season and episode numbers.
macro_rules! item_select {
    ($tail:literal) => {
        concat!("SELECT m.id, m.kind, m.title, m.year, m.path, m.size, m.mtime, \
    m.monitor_mode, m.quality_profile, \
    COALESCE(p.position_seconds, 0.0) AS resume_seconds, COALESCE(p.watched, 0) AS watched, \
    p.updated_at AS played_at, \
    (SELECT e.season FROM episodes e WHERE e.path = m.path ORDER BY e.episode LIMIT 1) AS season, \
    (SELECT e.episode FROM episodes e WHERE e.path = m.path ORDER BY e.episode LIMIT 1) AS episode \
    FROM media_items m LEFT JOIN playback_state p ON p.item_id = m.id ", $tail)
    };
}

#[derive(Deserialize)]
pub(crate) struct ItemQuery {
    kind: Option<String>,
    limit: Option<i64>,
}

async fn list_items(
    State(s): State<AppState>,
    Query(q): Query<ItemQuery>,
) -> Json<serde_json::Value> {
    let Some(db) = &s.db else {
        return Json(json!([]));
    };
    let limit = q.limit.unwrap_or(200).clamp(1, 1000);
    let rows = if let Some(kind) = q.kind {
        sqlx::query(item_select!(
            "WHERE lower(m.kind)=lower(?) ORDER BY m.title COLLATE NOCASE LIMIT ?"
        ))
        .bind(kind)
        .bind(limit)
        .fetch_all(db)
        .await
        .unwrap_or_default()
    } else {
        sqlx::query(item_select!("ORDER BY m.title COLLATE NOCASE LIMIT ?"))
            .bind(limit)
            .fetch_all(db)
            .await
            .unwrap_or_default()
    };
    Json(items_json(&rows))
}

async fn list_latest(State(s): State<AppState>) -> Json<serde_json::Value> {
    let Some(db) = &s.db else {
        return Json(json!([]));
    };
    let rows = sqlx::query(item_select!("ORDER BY m.updated_at DESC LIMIT 12"))
        .fetch_all(db)
        .await
        .unwrap_or_default();
    Json(items_json(&rows))
}

async fn get_item(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    let row = sqlx::query(
        "SELECT id, kind, title, year, path, size, mtime, monitor_mode, quality_profile, target_path FROM media_items WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(db)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
    .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    Ok(Json(json!({
        "id": row.get::<String, _>("id"),
        "kind": row.get::<String, _>("kind"),
        "title": row.get::<String, _>("title"),
        "year": row.try_get::<i64, _>("year").ok(),
        "path": row.get::<String, _>("path"),
        "size": row.get::<i64, _>("size"),
        "mtime": row.get::<String, _>("mtime"),
        "monitor_mode": row.try_get::<String, _>("monitor_mode").unwrap_or_else(|_| "all".to_string()),
        "quality_profile": row.try_get::<String, _>("quality_profile").ok(),
        "target_path": row.try_get::<String, _>("target_path").ok(),
    })))
}

#[derive(Deserialize)]
pub(crate) struct MonitorReq {
    mode: String,
}

async fn set_monitor_mode(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<MonitorReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let mode = req.mode.trim().to_ascii_lowercase();
    if !matches!(
        mode.as_str(),
        "all" | "future" | "first" | "latest" | "none"
    ) {
        return Err(ApiError::bad_request(
            "monitor mode must be all, future, first, latest, or none",
        ));
    }
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    let result = sqlx::query("UPDATE media_items SET monitor_mode = ? WHERE id = ?")
        .bind(&mode)
        .bind(&id)
        .execute(db)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("item not found: {id}")));
    }
    Ok(Json(json!({"ok": true, "id": id, "monitor_mode": mode})))
}

#[derive(Deserialize)]
pub(crate) struct IdentifyReq {
    tmdb_id: Option<i64>,
    #[serde(default)]
    kind: Option<String>,
}

async fn identify_item(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<IdentifyReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    let meta = serde_json::json!({"tmdb_id": req.tmdb_id, "kind": req.kind}).to_string();
    let result = sqlx::query(
        "UPDATE media_items SET metadata_json = ?, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(&meta)
    .bind(&id)
    .execute(db)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("item not found: {id}")));
    }
    Ok(Json(json!({"ok": true, "id": id, "tmdb_id": req.tmdb_id})))
}

#[derive(Deserialize)]
pub(crate) struct BulkEditReq {
    ids: Vec<String>,
    #[serde(default)]
    monitor_mode: Option<String>,
}

async fn bulk_edit_items(
    State(s): State<AppState>,
    Json(req): Json<BulkEditReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    let mut updated = 0i64;
    if let Some(mode) = req.monitor_mode {
        let mode = mode.trim().to_ascii_lowercase();
        if !matches!(
            mode.as_str(),
            "all" | "future" | "first" | "latest" | "none"
        ) {
            return Err(ApiError::bad_request("invalid monitor mode"));
        }
        for id in &req.ids {
            let r = sqlx::query("UPDATE media_items SET monitor_mode = ? WHERE id = ?")
                .bind(&mode)
                .bind(id)
                .execute(db)
                .await
                .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
            updated += r.rows_affected() as i64;
        }
    }
    Ok(Json(json!({"ok": true, "updated": updated})))
}

async fn delete_item(
    State(s): State<AppState>,
    Path(id): Path<String>,
    current: Option<Extension<CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    users::require_permission(db, &current, users::Permission::DeleteMedia).await?;
    // Without `media` the row only proves the item exists.
    #[cfg_attr(not(feature = "media"), allow(unused_variables))]
    let row = sqlx::query("SELECT path FROM media_items WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    #[cfg(feature = "media")]
    let path: String = row.get("path");
    #[cfg(feature = "media")]
    let p = std::path::Path::new(&path);
    #[cfg(feature = "media")]
    let trash_root = s.roots.lock().unwrap().trash.clone();
    #[cfg_attr(not(feature = "media"), allow(unused_mut))]
    let mut trashed: Option<std::path::PathBuf> = None;
    #[cfg(feature = "media")]
    if let Some(tr) = trash_root
        && p.exists()
        && let Ok(dest) = crate::import::trash(p, &tr)
    {
        trashed = Some(dest);
    }
    sqlx::query("DELETE FROM media_items WHERE id = ?")
        .bind(&id)
        .execute(db)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(
        json!({"ok": true, "id": id, "trashed": trashed.map(|x| x.to_string_lossy().to_string())}),
    ))
}
