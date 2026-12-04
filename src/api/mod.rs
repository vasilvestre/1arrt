use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Row, SqlitePool};
use std::sync::{Arc, Mutex};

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
    pub library_root: Option<std::path::PathBuf>,
    pub scan_roots: Vec<std::path::PathBuf>,
    /// TMDB client. `None` when `ONERARRT_TMDB_API_KEY` is unset.
    pub tmdb: Option<Arc<TmdbProvider>>,
    pub scan_progress: Arc<tokio::sync::broadcast::Sender<crate::domain::ScanProgress>>,
    pub config: Option<crate::config::Config>,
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
            library_root: None,
            scan_roots: Vec::new(),
            #[cfg(feature = "media")]
            tmdb: None,
            #[cfg(feature = "media")]
            scan_progress: Arc::new(tokio::sync::broadcast::channel(64).0),
            config: None,
        }
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct DownloadClientCfg {
    pub kind: String,
    pub name: String,
    pub url: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub save_path: Option<String>,
    pub category: Option<String>,
}

impl AppState {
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
            library_root: None,
            scan_roots: Vec::new(),
            #[cfg(feature = "media")]
            tmdb: None,
            #[cfg(feature = "media")]
            scan_progress: Arc::new(tokio::sync::broadcast::channel(64).0),
            config: None,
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
        let mut state = Self::from_pool(db).await?;
        // config fallback
        #[cfg(feature = "arr")]
        if state.download_client_cfgs.lock().unwrap().is_empty() {
            if let Some(q) = &cfg.downloads.qbittorrent {
                let password =
                    std::env::var("ONERARRT_QBIT_PASSWORD").unwrap_or_else(|_| q.password.clone());
                let cfgc = DownloadClientCfg {
                    kind: "qbittorrent".to_string(),
                    name: "qBittorrent".to_string(),
                    url: q.url.clone(),
                    username: Some(q.username.clone()),
                    password: Some(password.clone()),
                    save_path: None,
                    category: None,
                };
                state.download_client_cfgs.lock().unwrap().push(cfgc);
                let mut client = crate::download::QBittorrentClient::new(
                    q.url.clone(),
                    q.username.clone(),
                    password,
                );
                client.save_path = q.save_path.clone();
                client.category = q.category.clone();
                state.download_client = Arc::new(Mutex::new(Some(Arc::new(client))));
            }
        } else {
            // rebuild client from persisted cfg
            if let Some(c) = state.download_client_cfgs.lock().unwrap().first() {
                let password = c.password.clone().unwrap_or_default();
                let mut client = crate::download::QBittorrentClient::new(
                    c.url.clone(),
                    c.username.clone().unwrap_or_default(),
                    password,
                );
                client.save_path = c.save_path.clone();
                client.category = c.category.clone();
                state.download_client = Arc::new(Mutex::new(Some(Arc::new(client))));
            }
        }
        if cfg.completed_downloads.is_some() {
            *state.completed_downloads.lock().unwrap() = cfg.completed_downloads.clone();
        }
        if state.library_root.is_none() {
            state.library_root = cfg.roots.movies.clone();
        }
        state.scan_roots = cfg.all_roots();
        state.config = Some(cfg.clone());
        #[cfg(feature = "media")]
        {
            let key = cfg
                .tmdb_api_key
                .clone()
                .or_else(|| {
                    cfg.downloads
                        .qbittorrent
                        .as_ref()
                        .and_then(|q| q.tmdb_api_key.clone())
                })
                .filter(|k| !k.trim().is_empty())
                .or_else(|| std::env::var("ONERARRT_TMDB_API_KEY").ok());
            state.tmdb = tmdb_from_key(cache_pool, key)?;
        }
        Ok(state)
    }
}

#[cfg(feature = "media")]
/// Build the TMDB client from the config key or `ONERARRT_TMDB_API_KEY`.
///
/// The cache shares the application database so searches and details survive restarts.
/// The image base stays at the compiled default until `load_configuration` runs.
fn tmdb_from_key(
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
struct IndexerReq {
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
struct TestIndexerReq {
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
struct SearchQuery {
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
    let mut router = Router::new()
        .route("/api/v1/tasks", get(list_tasks))
        .route("/api/v1/items", get(list_items))
        .route("/api/v1/items/latest", get(list_latest))
        .route("/api/v1/items/{id}", get(get_item))
        .route("/api/v1/stats", get(stats))
        .route("/api/v1/version", get(version))
        .route("/api/v1/openapi.json", get(openapi))
        .route("/api/v1/capabilities", get(capabilities))
        .route("/api/v1/debug/routes", get(debug_routes))
        .route("/api/v1/debug/schema", get(debug_schema))
        .route("/api/v1/debug/health", get(debug_health))
        .route("/api/v1/debug/pprof", get(debug_pprof))
        .route("/api/v1/audit", get(list_audit));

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
            .route(
                "/api/v1/settings/completed-downloads",
                post(set_completed_downloads),
            )
            .route(
                "/api/v1/download-clients",
                get(list_download_clients).post(add_download_client),
            )
            .route("/api/v1/download-clients/test", post(test_download_client))
            .route("/api/v1/requests", get(list_requests).post(create_request))
            .route("/api/v1/requests/{id}/approve", post(approve_request))
            .route("/api/v1/requests/{id}/decline", post(decline_request))
            .route("/api/v1/requests/{id}", delete(delete_request))
            .route("/api/v1/debug/config", get(debug_config));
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
            .route("/api/v1/events", get(events));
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
    let url = if !best.download_url.is_empty() {
        best.download_url.clone()
    } else {
        best.magnet.clone().unwrap_or_default()
    };
    if url.is_empty() {
        return Err(ApiError::bad_request("no download url"));
    }
    let hash = client.add(&url).await.map_err(ApiError::from)?;
    tracing::info!(id = item.id, title = %item.title, hash = %hash, "request fulfilled via qBittorrent");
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
        return Ok(Json(apply_profile(
            releases,
            q.profile.as_deref(),
            q.strict,
        )));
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
    Ok(Json(apply_profile(
        releases,
        q.profile.as_deref(),
        q.strict,
    )))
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
struct MetadataSearchQuery {
    q: Option<String>,
}

#[derive(Deserialize)]
struct MatchRequest {
    filename: String,
}

#[derive(Serialize)]
struct ScoredMatch {
    confidence: f32,
    candidate: SearchCandidate,
}

impl From<&Match> for ScoredMatch {
    fn from(scored: &Match) -> Self {
        Self {
            confidence: scored.confidence,
            candidate: scored.candidate.clone(),
        }
    }
}

/// A confirmation row returned by the match endpoint after it is persisted.
#[derive(Serialize)]
struct ConfirmationMatch {
    id: i64,
    filename: String,
    kind: String,
    confidence: f32,
    query: MatchQuery,
    best: ScoredMatch,
    alternatives: Vec<ScoredMatch>,
}

/// JSON shape of [`MatchOutcome`] with the persisted confirmation id added.
#[derive(Serialize)]
struct MatchResponse {
    auto: Vec<ScoredMatch>,
    needs_confirmation: Vec<ConfirmationMatch>,
    unmatched: Vec<MatchQuery>,
}

#[derive(Serialize)]
struct ConfirmationRow {
    id: i64,
    filename: String,
    kind: String,
    candidate_json: String,
    confidence: f32,
    created_at: String,
}

/// A media request, from `pending` through `approved`, `declined`, or `available`.
#[derive(Serialize)]
struct RequestRow {
    id: i64,
    title: String,
    year: Option<i32>,
    kind: String,
    status: String,
    requested_by: String,
    created_at: String,
    updated_at: String,
}

#[derive(Deserialize)]
struct RequestReq {
    #[serde(default)]
    title: String,
    #[serde(default)]
    year: Option<i32>,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    requested_by: Option<String>,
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
            requested_by,
        })
    }
}

struct NewRequest {
    title: String,
    year: Option<i32>,
    kind: String,
    requested_by: String,
}

#[cfg(feature = "media")]
fn tmdb(state: &AppState) -> Result<&Arc<TmdbProvider>, ApiError> {
    state.tmdb.as_ref().ok_or_else(|| {
        ApiError::service_unavailable(
            "TMDB API key is not configured; set ONERARRT_TMDB_API_KEY and restart the server",
        )
    })
}

fn db_pool(state: &AppState) -> Result<&SqlitePool, ApiError> {
    state
        .db
        .as_ref()
        .ok_or_else(|| ApiError::service_unavailable("database is not configured"))
}

#[cfg(feature = "media")]
async fn metadata_movie_search(
    State(state): State<AppState>,
    Query(params): Query<MetadataSearchQuery>,
) -> Result<Json<Vec<SearchCandidate>>, ApiError> {
    let client = tmdb(&state)?;
    let query = params.q.unwrap_or_default();
    let query = query.trim();
    if query.is_empty() {
        return Err(ApiError::bad_request("query parameter q is required"));
    }
    Ok(Json(client.search_movie(query, None).await?))
}

#[cfg(feature = "media")]
async fn metadata_series_search(
    State(state): State<AppState>,
    Query(params): Query<MetadataSearchQuery>,
) -> Result<Json<Vec<SearchCandidate>>, ApiError> {
    let client = tmdb(&state)?;
    let query = params.q.unwrap_or_default();
    let query = query.trim();
    if query.is_empty() {
        return Err(ApiError::bad_request("query parameter q is required"));
    }
    Ok(Json(client.search_series(query, None).await?))
}

#[cfg(feature = "media")]
async fn metadata_movie(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<MovieMetadata>, ApiError> {
    let client = tmdb(&state)?;
    Ok(Json(client.get_movie(id).await?))
}

#[cfg(feature = "media")]
async fn metadata_series(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<SeriesMetadata>, ApiError> {
    let client = tmdb(&state)?;
    Ok(Json(client.get_series(id).await?))
}

#[cfg(feature = "media")]
async fn metadata_season(
    State(state): State<AppState>,
    Path((id, season)): Path<(i64, i32)>,
) -> Result<Json<SeasonMetadata>, ApiError> {
    let client = tmdb(&state)?;
    Ok(Json(client.get_season(id, season).await?))
}

/// Match a filename against movie and series search results.
///
/// The best candidate decides the outcome. Confident matches are returned as `auto`.
/// Mid-confidence matches are stored in `confirmations` and returned with their row id.
#[cfg(feature = "media")]
async fn metadata_match(
    State(state): State<AppState>,
    Json(request): Json<MatchRequest>,
) -> Result<Json<MatchResponse>, ApiError> {
    let client = tmdb(&state)?;
    let filename = request.filename.trim().to_string();
    if filename.is_empty() {
        return Err(ApiError::bad_request("filename is required"));
    }

    let query = MatchQuery::parse(&filename);
    if query.title.is_empty() {
        return Err(ApiError::bad_request("filename does not contain a title"));
    }

    let movies = search_or_empty(client.search_movie(&query.title, query.year).await, "movie");
    let series = search_or_empty(
        client.search_series(&query.title, query.year).await,
        "series",
    );

    let mut combined = Vec::with_capacity(movies.len() + series.len());
    combined.extend(movies.iter().cloned());
    combined.extend(series.iter().cloned());

    let Some(best) = best_match(&query, &combined) else {
        return Ok(Json(MatchResponse {
            auto: Vec::new(),
            needs_confirmation: Vec::new(),
            unmatched: vec![query],
        }));
    };

    match best.class() {
        MatchClass::Auto => Ok(Json(MatchResponse {
            auto: vec![ScoredMatch::from(&best)],
            needs_confirmation: Vec::new(),
            unmatched: Vec::new(),
        })),
        MatchClass::NoMatch => Ok(Json(MatchResponse {
            auto: Vec::new(),
            needs_confirmation: Vec::new(),
            unmatched: vec![query],
        })),
        MatchClass::NeedsConfirmation => {
            let kind = if movies.iter().any(|item| item == &best.candidate) {
                "movie"
            } else {
                "series"
            };

            let mut alternatives: Vec<Match> = combined
                .iter()
                .filter(|candidate| *candidate != &best.candidate)
                .map(|candidate| Match {
                    confidence: score(&query, candidate),
                    candidate: candidate.clone(),
                })
                .filter(|scored| scored.confidence >= CONFIRMATION_THRESHOLD)
                .collect();
            alternatives.sort_by(|left, right| {
                right
                    .confidence
                    .partial_cmp(&left.confidence)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            alternatives.truncate(5);

            let candidate_json = serde_json::to_string(&best.candidate)
                .map_err(|error| ApiError::from(Error::Other(error.to_string())))?;
            let id = insert_confirmation(
                db_pool(&state)?,
                &filename,
                kind,
                &candidate_json,
                best.confidence,
            )
            .await?;

            Ok(Json(MatchResponse {
                auto: Vec::new(),
                needs_confirmation: vec![ConfirmationMatch {
                    id,
                    filename,
                    kind: kind.to_string(),
                    confidence: best.confidence,
                    query: query.clone(),
                    best: ScoredMatch::from(&best),
                    alternatives: alternatives.iter().map(ScoredMatch::from).collect(),
                }],
                unmatched: Vec::new(),
            }))
        }
    }
}

#[cfg(feature = "media")]
fn search_or_empty(
    result: Result<Vec<SearchCandidate>, MetadataError>,
    label: &str,
) -> Vec<SearchCandidate> {
    match result {
        Ok(results) => results,
        Err(error) => {
            tracing::warn!(kind = label, error = %error, "TMDB search failed while matching");
            Vec::new()
        }
    }
}

#[cfg(feature = "media")]
async fn insert_confirmation(
    pool: &SqlitePool,
    filename: &str,
    kind: &str,
    candidate_json: &str,
    confidence: f32,
) -> Result<i64, ApiError> {
    let result = sqlx::query(
        "INSERT INTO confirmations (filename, kind, candidate_json, confidence)
         VALUES (?, ?, ?, ?)",
    )
    .bind(filename)
    .bind(kind)
    .bind(candidate_json)
    .bind(f64::from(confidence))
    .execute(pool)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?;
    Ok(result.last_insert_rowid())
}

#[cfg(feature = "media")]
async fn list_confirmations(
    State(state): State<AppState>,
) -> Result<Json<Vec<ConfirmationRow>>, ApiError> {
    let pool = db_pool(&state)?;
    let rows = sqlx::query(
        "SELECT id, filename, kind, candidate_json, confidence, created_at
         FROM confirmations ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(confirmation_from_row(&row)?);
    }
    Ok(Json(items))
}

#[cfg(feature = "media")]
async fn accept_confirmation(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<ConfirmationRow>, ApiError> {
    let pool = db_pool(&state)?;
    let row = sqlx::query(
        "SELECT id, filename, kind, candidate_json, confidence, created_at
         FROM confirmations WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?
    .ok_or_else(|| ApiError::not_found(format!("confirmation not found: {id}")))?;

    let item = confirmation_from_row(&row)?;
    delete_confirmation_row(pool, id).await?;
    tracing::info!(id, filename = %item.filename, "confirmation accepted");
    Ok(Json(item))
}

#[cfg(feature = "media")]
async fn dismiss_confirmation(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&state)?;
    delete_confirmation_row(pool, id).await?;
    Ok(Json(json!({ "ok": true, "id": id })))
}

#[cfg(feature = "media")]
async fn delete_confirmation(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&state)?;
    delete_confirmation_row(pool, id).await?;
    Ok(StatusCode::OK)
}

#[cfg(feature = "media")]
async fn delete_confirmation_row(pool: &SqlitePool, id: i64) -> Result<(), ApiError> {
    let result = sqlx::query("DELETE FROM confirmations WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|error| ApiError::from(db_error(error)))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("confirmation not found: {id}")));
    }
    Ok(())
}

#[cfg(feature = "media")]
fn confirmation_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<ConfirmationRow, ApiError> {
    let confidence: f64 = row
        .try_get("confidence")
        .map_err(|error| ApiError::from(db_error(error)))?;
    Ok(ConfirmationRow {
        id: row
            .try_get("id")
            .map_err(|error| ApiError::from(db_error(error)))?,
        filename: row
            .try_get("filename")
            .map_err(|error| ApiError::from(db_error(error)))?,
        kind: row
            .try_get("kind")
            .map_err(|error| ApiError::from(db_error(error)))?,
        candidate_json: row
            .try_get("candidate_json")
            .map_err(|error| ApiError::from(db_error(error)))?,
        confidence: confidence as f32,
        created_at: row
            .try_get("created_at")
            .map_err(|error| ApiError::from(db_error(error)))?,
    })
}

#[cfg(feature = "arr")]
async fn list_requests(State(state): State<AppState>) -> Result<Json<Vec<RequestRow>>, ApiError> {
    let pool = db_pool(&state)?;
    let rows = sqlx::query(
        "SELECT id, title, year, kind, status, requested_by, created_at, updated_at
         FROM requests ORDER BY id DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(request_from_row(&row)?);
    }
    Ok(Json(items))
}

#[cfg(feature = "arr")]
async fn create_request(
    State(state): State<AppState>,
    Json(req): Json<RequestReq>,
) -> Result<(StatusCode, Json<RequestRow>), ApiError> {
    let new = req.validate()?;
    let pool = db_pool(&state)?;
    let result = sqlx::query(
        "INSERT INTO requests (title, year, kind, status, requested_by)
         VALUES (?, ?, ?, 'pending', ?)",
    )
    .bind(&new.title)
    .bind(new.year)
    .bind(&new.kind)
    .bind(&new.requested_by)
    .execute(pool)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?;

    let item = request_by_id(pool, result.last_insert_rowid()).await?;
    insert_audit(
        pool,
        "request.create",
        Some(&item.id.to_string()),
        "api",
        "ok",
    )
    .await;
    tracing::info!(id = item.id, title = %item.title, "request created");
    Ok((StatusCode::CREATED, Json(item)))
}

#[cfg(feature = "arr")]
async fn approve_request(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<RequestRow>, ApiError> {
    let item = set_request_status(&state, id, "approved").await?;
    if let Some(pool) = &state.db {
        insert_audit(pool, "request.approve", Some(&id.to_string()), "api", "ok").await;
    }
    if let Err(err) = fulfill_request(&state, &item).await {
        tracing::warn!(id = item.id, error = ?err, "request fulfillment failed");
    } else if state.download_client.lock().unwrap().is_some() {
        let _ = set_request_status(&state, id, "available").await;
    }
    let pool = db_pool(&state)?;
    let item = request_by_id(pool, id).await.unwrap_or(item);
    Ok(Json(item))
}

#[cfg(feature = "arr")]
async fn decline_request(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<RequestRow>, ApiError> {
    let item = set_request_status(&state, id, "declined").await?;
    if let Some(pool) = &state.db {
        insert_audit(pool, "request.decline", Some(&id.to_string()), "api", "ok").await;
    }
    Ok(Json(item))
}

#[cfg(feature = "arr")]
async fn set_request_status(
    state: &AppState,
    id: i64,
    status: &str,
) -> Result<RequestRow, ApiError> {
    let pool = db_pool(state)?;
    let result =
        sqlx::query("UPDATE requests SET status = ?, updated_at = datetime('now') WHERE id = ?")
            .bind(status)
            .bind(id)
            .execute(pool)
            .await
            .map_err(|error| ApiError::from(db_error(error)))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("request not found: {id}")));
    }

    let item = request_by_id(pool, id).await?;
    tracing::info!(id, status, "request status changed");
    Ok(item)
}

#[cfg(feature = "arr")]
async fn delete_request(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&state)?;
    let result = sqlx::query("DELETE FROM requests WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|error| ApiError::from(db_error(error)))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("request not found: {id}")));
    }
    tracing::info!(id, "request deleted");
    Ok(StatusCode::OK)
}

#[cfg(feature = "arr")]
async fn request_by_id(pool: &SqlitePool, id: i64) -> Result<RequestRow, ApiError> {
    let row = sqlx::query(
        "SELECT id, title, year, kind, status, requested_by, created_at, updated_at
         FROM requests WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?
    .ok_or_else(|| ApiError::not_found(format!("request not found: {id}")))?;
    request_from_row(&row)
}

#[cfg(feature = "arr")]
fn request_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<RequestRow, ApiError> {
    let map = |error| ApiError::from(db_error(error));
    Ok(RequestRow {
        id: row.try_get("id").map_err(map)?,
        title: row.try_get("title").map_err(map)?,
        year: row.try_get("year").map_err(map)?,
        kind: row.try_get("kind").map_err(map)?,
        status: row.try_get("status").map_err(map)?,
        requested_by: row.try_get("requested_by").map_err(map)?,
        created_at: row.try_get("created_at").map_err(map)?,
        updated_at: row.try_get("updated_at").map_err(map)?,
    })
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

    fn service_unavailable(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: message.into(),
        }
    }
}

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
        sqlx::query("SELECT kind, name, url, username, password, save_path, category FROM download_clients ORDER BY id")
            .fetch_all(db)
            .await
            .map_err(db_error)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(DownloadClientCfg {
            kind: row.try_get("kind").map_err(db_error)?,
            name: row.try_get("name").map_err(db_error)?,
            url: row.try_get("url").map_err(db_error)?,
            username: row.try_get("username").ok().flatten(),
            password: row.try_get("password").ok().flatten(),
            save_path: row.try_get("save_path").ok().flatten(),
            category: row.try_get("category").ok().flatten(),
        });
    }
    Ok(out)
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
    let client = s.download_client.lock().unwrap().clone().ok_or_else(|| {
        ApiError::bad_request("no download client configured; add one in Settings")
    })?;
    let hash = client.add(&url).await.map_err(ApiError::from)?;
    s.downloads.lock().unwrap().push(url.clone());
    tracing::info!(url = %url, hash = %hash, "grab sent to qBittorrent");
    Ok(Json(json!({ "ok": true, "hash": hash })))
}

// ---- download clients ----

#[derive(Deserialize)]
struct DownloadClientReq {
    kind: Option<String>,
    name: String,
    url: String,
    username: Option<String>,
    password: Option<String>,
    save_path: Option<String>,
    category: Option<String>,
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
    let cfg = DownloadClientCfg {
        kind: req.kind.unwrap_or_else(|| "qbittorrent".to_string()),
        name: req.name.trim().to_string(),
        url: req.url.trim().to_string(),
        username: req.username,
        password: req.password,
        save_path: req.save_path,
        category: req.category,
    };
    {
        let mut cfgs = s.download_client_cfgs.lock().unwrap();
        if let Some(pos) = cfgs.iter().position(|c| c.name == cfg.name) {
            cfgs[pos] = cfg.clone();
        } else {
            cfgs.push(cfg.clone());
        }
    }

    if let Some(db) = &s.db {
        let _ = sqlx::query("DELETE FROM download_clients WHERE name = ?")
            .bind(&cfg.name)
            .execute(db)
            .await;
        let _ = sqlx::query(
            "INSERT INTO download_clients (kind, name, url, username, password, save_path, category) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&cfg.kind)
        .bind(&cfg.name)
        .bind(&cfg.url)
        .bind(&cfg.username)
        .bind(&cfg.password)
        .bind(&cfg.save_path)
        .bind(&cfg.category)
        .execute(db)
        .await;
    }
    if cfg.kind == "qbittorrent" {
        let password = cfg.password.clone().unwrap_or_default();
        let username = cfg.username.clone().unwrap_or_default();
        let mut client =
            crate::download::QBittorrentClient::new(cfg.url.clone(), username, password);
        client.save_path = cfg.save_path.clone();
        client.category = cfg.category.clone();
        *s.download_client.lock().unwrap() = Some(Arc::new(client));
    }
    Ok(Json(json!({"ok": true, "name": cfg.name})))
}

#[cfg(feature = "arr")]
async fn test_download_client(
    State(_s): State<AppState>,
    Json(req): Json<DownloadClientReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let client = crate::download::QBittorrentClient::new(
        req.url.trim().to_string(),
        req.username.clone().unwrap_or_default(),
        req.password.clone().unwrap_or_default(),
    );
    client.list().await.map_err(ApiError::from)?;
    Ok(Json(json!({"ok": true})))
}

#[cfg(feature = "arr")]
async fn set_completed_downloads(
    State(s): State<AppState>,
    Json(path): Json<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let p = std::path::PathBuf::from(path.trim());
    *s.completed_downloads.lock().unwrap() = Some(p.clone());
    Ok(Json(json!({"ok": true, "path": p})))
}

#[cfg(feature = "arr")]
async fn scan_imports(State(s): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let root = s.completed_downloads.lock().unwrap().clone();
    let Some(root) = root else {
        return Err(ApiError::bad_request(
            "completed_downloads not configured in config.toml",
        ));
    };
    if !root.exists() {
        return Err(ApiError::not_found(format!(
            "completed_downloads path not found: {}",
            root.display()
        )));
    }
    let pool = db_pool(&s)?;
    let mut reports = Vec::new();
    let entries =
        std::fs::read_dir(root.clone()).map_err(|e| ApiError::bad_request(e.to_string()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let meta = crate::importer::ImportMetadata {
            title: title.clone(),
            year: None,
            quality_full: None,
            video_codec: None,
            audio_codec: None,
            audio_channels: None,
            release_group: None,
            original_title: None,
            original_filename: Some(
                path.file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default(),
            ),
            tmdb_id: None,
            imdb_id: None,
            series_title: None,
            season: None,
            episodes: Vec::new(),
            air_date: None,
            absolute: None,
            track: None,
            track_title: None,
            album: None,
            artist: None,
            medium: None,
            medium_count: None,
            media_info_video_codec: None,
            media_info_audio_codec: None,
            media_info_audio_channels: None,
        };
        let dest_root = root
            .parent()
            .map(|p| p.join("library"))
            .unwrap_or_else(|| std::path::PathBuf::from("/tmp/onerarrt-library"));
        let _ = std::fs::create_dir_all(&dest_root);
        let req = crate::importer::ImportRequest {
            source: &path,
            root: &dest_root,
            kind: crate::domain::MediaKind::Movie,
            metadata: &meta,
            mode: crate::import::Mode::HardlinkPreferred,
            trash_root: None,
            trash_on_failure: false,
            dry_run: false,
        };
        let report = crate::importer::import_and_record(pool, &req).await;
        if (report.status == crate::importer::ImportStatus::Imported
            || report.status == crate::importer::ImportStatus::Duplicate)
            && let Some(dest) = &report.destination
            && let Ok(meta) = std::fs::metadata(dest)
        {
            let mtime = meta
                .modified()
                .ok()
                .map(chrono::DateTime::<chrono::Utc>::from)
                .unwrap_or_else(chrono::Utc::now);
            let id = crate::domain::MediaItem::stable_id(&dest.to_string_lossy());
            let _ = sqlx::query(
                        "INSERT INTO media_items (id, kind, title, year, path, size, mtime, content_hash, metadata_json)
                         VALUES (?, 'Movie', ?, NULL, ?, ?, ?, NULL, NULL)
                         ON CONFLICT(path) DO UPDATE SET
                           id=excluded.id, kind=excluded.kind, title=excluded.title,
                           size=excluded.size, mtime=excluded.mtime, updated_at=datetime('now')",
                    )
                    .bind(id.to_string())
                    .bind(dest.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())
                    .bind(dest.to_string_lossy().to_string())
                    .bind(meta.len() as i64)
                    .bind(mtime.to_rfc3339())
                    .execute(pool)
                    .await;
        }
        reports.push(serde_json::json!({
            "source": report.source,
            "destination": report.destination,
            "status": format!("{:?}", report.status),
            "reason": report.reason,
        }));
    }
    Ok(Json(json!(reports)))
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

#[derive(Deserialize)]
struct ItemQuery {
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
        sqlx::query(
            "SELECT id, kind, title, year, path, size, mtime FROM media_items WHERE lower(kind)=lower(?) ORDER BY title COLLATE NOCASE LIMIT ?",
        )
        .bind(kind)
        .bind(limit)
        .fetch_all(db)
        .await
        .unwrap_or_default()
    } else {
        sqlx::query(
            "SELECT id, kind, title, year, path, size, mtime FROM media_items ORDER BY title COLLATE NOCASE LIMIT ?",
        )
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
    let rows = sqlx::query(
        "SELECT id, kind, title, year, path, size, mtime FROM media_items ORDER BY updated_at DESC LIMIT 12",
    )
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
        "SELECT id, kind, title, year, path, size, mtime FROM media_items WHERE id = ?",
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
    })))
}

async fn stats(State(s): State<AppState>) -> Json<serde_json::Value> {
    let Some(db) = &s.db else {
        return Json(json!({"movies":0,"series":0,"anime":0,"music":0,"total":0}));
    };
    let rows = sqlx::query("SELECT kind, COUNT(*) as n FROM media_items GROUP BY kind")
        .fetch_all(db)
        .await
        .unwrap_or_default();
    let mut out = json!({"movies":0,"series":0,"anime":0,"music":0,"total":0});
    let mut total = 0i64;
    for r in rows {
        let kind: String = r.get("kind");
        let n: i64 = r.get("n");
        total += n;
        let key = match kind.as_str() {
            "Movie" => "movies",
            "Series" => "series",
            "Anime" => "anime",
            "Music" => "music",
            _ => "total",
        };
        out[key] = json!(n);
    }
    out["total"] = json!(total);
    Json(out)
}

async fn version() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "name": "onerarrt",
        "version": env!("CARGO_PKG_VERSION"),
        "git_commit": option_env!("ONERARRT_GIT_COMMIT"),
    }))
}

async fn capabilities(State(s): State<AppState>) -> Json<serde_json::Value> {
    #[cfg(feature = "arr")]
    let download_client_configured = s.download_client.lock().unwrap().is_some();
    #[cfg(not(feature = "arr"))]
    let download_client_configured = false;
    #[cfg(feature = "media")]
    let tmdb_configured = s.tmdb.is_some();
    #[cfg(not(feature = "media"))]
    let tmdb_configured = false;
    Json(serde_json::json!({
        "features": [
            "scan", "rebuild_index", "indexers", "search", "requests",
            "confirmations", "downloads", "metadata", "items", "stats"
        ],
        "enabled_features": crate::features::enabled_features(),
        "tmdb_configured": tmdb_configured,
        "download_client_configured": download_client_configured,
        "completed_downloads": s.completed_downloads.lock().unwrap().clone(),
    }))
}

#[cfg(feature = "arr")]
async fn debug_config(State(s): State<AppState>) -> Json<serde_json::Value> {
    #[cfg(feature = "arr")]
    let indexers = s.indexers.lock().unwrap().clone();
    #[cfg(not(feature = "arr"))]
    let indexers: Vec<IndexerConfig> = Vec::new();
    #[cfg(feature = "arr")]
    let clients = s.download_client_cfgs.lock().unwrap().clone();
    #[cfg(not(feature = "arr"))]
    let clients: Vec<DownloadClientCfg> = Vec::new();
    #[cfg(feature = "media")]
    let tmdb_configured = s.tmdb.is_some();
    #[cfg(not(feature = "media"))]
    let tmdb_configured = false;
    Json(serde_json::json!({
        "indexers": indexers.iter().map(public_indexer).collect::<Vec<_>>(),
        "download_clients": clients.iter().map(|c| serde_json::json!({
            "kind": c.kind,
            "name": c.name,
            "url": c.url,
            "username": c.username,
            "has_password": c.password.is_some(),
        })).collect::<Vec<_>>(),
        "tmdb_configured": tmdb_configured,
        "completed_downloads": s.completed_downloads.lock().unwrap().clone(),
    }))
}

async fn debug_routes() -> Json<serde_json::Value> {
    let routes = vec![
        "GET /healthz",
        "GET /readyz",
        "GET /metrics",
        "GET /api/v1/version",
        "GET /api/v1/capabilities",
        "GET /api/v1/debug/config",
        "GET /api/v1/debug/routes",
        "GET /api/v1/debug/schema",
        "GET /api/v1/debug/health",
        "GET /api/v1/debug/pprof",
        "POST /api/v1/scan",
        "GET /api/v1/events",
        "GET /api/v1/audit",
        "GET /api/v1/openapi.json",
        "GET /api/v1/indexers",
        "POST /api/v1/indexers",
        "DELETE /api/v1/indexers/{id}",
        "POST /api/v1/indexers/test",
        "GET /api/v1/search",
        "GET /api/v1/profiles",
        "GET /api/v1/downloads",
        "POST /api/v1/downloads",
        "POST /api/v1/import/scan",
        "GET /api/v1/download-clients",
        "POST /api/v1/download-clients",
        "POST /api/v1/download-clients/test",
        "GET /api/v1/tasks",
        "GET /api/v1/items",
        "GET /api/v1/items/latest",
        "GET /api/v1/items/{id}",
        "GET /api/v1/stats",
    ];
    Json(serde_json::json!(routes))
}

async fn debug_schema(State(s): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows =
        sqlx::query("SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY type, name")
            .fetch_all(pool)
            .await
            .map_err(|error| ApiError::from(Error::Db(error.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "type": row.try_get::<String, _>("type").unwrap_or_default(),
                "name": row.try_get::<String, _>("name").unwrap_or_default(),
                "table": row.try_get::<String, _>("tbl_name").unwrap_or_default(),
                "sql": row.try_get::<String, _>("sql").ok(),
            })
        })
        .collect();
    Ok(Json(serde_json::json!(items)))
}

async fn debug_health(State(s): State<AppState>) -> Json<serde_json::Value> {
    let db_ok = if let Some(pool) = &s.db {
        sqlx::query_scalar::<_, i64>("SELECT 1")
            .fetch_one(pool)
            .await
            .is_ok()
    } else {
        false
    };
    let ffmpeg_ok = std::process::Command::new("ffmpeg")
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false);
    #[cfg(feature = "media")]
    let tmdb_configured = s.tmdb.is_some();
    #[cfg(not(feature = "media"))]
    let tmdb_configured = false;
    #[cfg(feature = "arr")]
    let download_client_configured = s.download_client.lock().unwrap().is_some();
    #[cfg(not(feature = "arr"))]
    let download_client_configured = false;
    Json(serde_json::json!({
        "database": db_ok,
        "ffmpeg": ffmpeg_ok,
        "tmdb_configured": tmdb_configured,
        "download_client_configured": download_client_configured,
    }))
}

async fn list_audit(State(s): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, action, target, actor, result, created_at FROM audit_log ORDER BY id DESC LIMIT 200",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| ApiError::from(Error::Db(error.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "id": row.try_get::<i64, _>("id").ok(),
                "action": row.try_get::<String, _>("action").ok(),
                "target": row.try_get::<String, _>("target").ok(),
                "actor": row.try_get::<String, _>("actor").ok(),
                "result": row.try_get::<String, _>("result").ok(),
                "created_at": row.try_get::<String, _>("created_at").ok(),
            })
        })
        .collect();
    Ok(Json(serde_json::json!(items)))
}

pub async fn insert_audit(
    pool: &SqlitePool,
    action: &str,
    target: Option<&str>,
    actor: &str,
    result: &str,
) {
    let _ =
        sqlx::query("INSERT INTO audit_log (action, target, actor, result) VALUES (?, ?, ?, ?)")
            .bind(action)
            .bind(target)
            .bind(actor)
            .bind(result)
            .execute(pool)
            .await;
}

async fn openapi() -> (
    [(axum::http::header::HeaderName, &'static str); 1],
    &'static str,
) {
    (
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        include_str!("../../docs/openapi.json"),
    )
}

async fn debug_pprof() -> (axum::http::StatusCode, &'static str) {
    (
        axum::http::StatusCode::OK,
        "profiling dump unavailable in this build",
    )
}

#[cfg(feature = "media")]
async fn scan_now(State(s): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let cfg = s
        .config
        .clone()
        .ok_or_else(|| ApiError::bad_request("config not available"))?;
    crate::media::scan::run_with_progress(
        pool,
        &cfg,
        false,
        Some(s.scan_progress.as_ref().clone()),
    )
    .await
    .map_err(|error| ApiError::from(Error::Other(error.to_string())))?;
    insert_audit(pool, "scan", None, "api", "ok").await;
    Ok(Json(serde_json::json!({"ok": true})))
}

#[cfg(feature = "media")]
async fn rebuild_index(State(s): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let cfg = s
        .config
        .clone()
        .ok_or_else(|| ApiError::bad_request("config not available"))?;
    crate::db::reset_catalog(pool)
        .await
        .map_err(ApiError::from)?;
    crate::media::scan::run_with_progress(pool, &cfg, true, Some(s.scan_progress.as_ref().clone()))
        .await
        .map_err(|error| ApiError::from(Error::Other(error.to_string())))?;
    insert_audit(pool, "rebuild_index", None, "api", "ok").await;
    Ok(Json(serde_json::json!({"ok": true})))
}

#[cfg(feature = "media")]
async fn events(
    State(s): State<AppState>,
) -> axum::response::sse::Sse<
    impl tokio_stream::Stream<Item = Result<axum::response::sse::Event, axum::Error>>,
> {
    use tokio_stream::StreamExt;
    let receiver = s.scan_progress.subscribe();
    let stream =
        tokio_stream::wrappers::BroadcastStream::new(receiver).filter_map(|result| match result {
            Ok(progress) => serde_json::to_string(&progress)
                .ok()
                .map(|data| Ok(axum::response::sse::Event::default().data(data))),
            Err(_) => Some(Ok(axum::response::sse::Event::default().data("lagged"))),
        });
    axum::response::sse::Sse::new(stream).keep_alive(axum::response::sse::KeepAlive::default())
}

fn items_json(rows: &[sqlx::sqlite::SqliteRow]) -> serde_json::Value {
    json!(
        rows.iter()
            .map(|r| json!({
                "id": r.get::<String, _>("id"),
                "kind": r.get::<String, _>("kind"),
                "title": r.get::<String, _>("title"),
                "year": r.try_get::<i64, _>("year").ok(),
                "path": r.get::<String, _>("path"),
                "size": r.get::<i64, _>("size"),
                "mtime": r.get::<String, _>("mtime"),
            }))
            .collect::<Vec<_>>()
    )
}

#[cfg(all(test, feature = "arr"))]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, header};
    use sqlx::sqlite::SqlitePoolOptions;
    use tower::ServiceExt;

    async fn body_json(response: Response) -> serde_json::Value {
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn json_request(method: Method, uri: &str, body: serde_json::Value) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    #[tokio::test]
    async fn local_search_when_no_indexers_configured() {
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/search?q=hello")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body[0]["indexer"], "local-test");
        assert_eq!(body[0]["download_url"], "/Videos/sample/stream?static=true");
    }

    #[tokio::test]
    async fn adds_lists_and_deletes_indexer() {
        let app = router();
        let add = json_request(
            Method::POST,
            "/api/v1/indexers",
            json!({
                "name": "demo",
                "kind": "torznab",
                "url": "http://localhost:9117",
                "api_key": "secret",
                "categories": [2000]
            }),
        );
        let response = app.clone().oneshot(add).await.unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(body_json(response).await["kind"], "torznab");

        let list = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/indexers")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = body_json(list).await;
        assert_eq!(body.as_array().unwrap().len(), 1);
        assert_eq!(body[0]["name"], "demo");

        let delete = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::DELETE)
                    .uri("/api/v1/indexers/demo")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(delete.status(), StatusCode::OK);

        let list = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/indexers")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(body_json(list).await.as_array().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn persists_indexers_in_sqlite() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();

        let state = AppState::from_pool(pool.clone()).await.unwrap();
        let app = router_with_state(state);
        let response = app
            .oneshot(json_request(
                Method::POST,
                "/api/v1/indexers",
                json!({
                    "name": "stored",
                    "kind": "prowlarr",
                    "url": "http://localhost:9696",
                    "api_key": "key"
                }),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);

        let rows: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM indexers")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(rows.0, 1);

        let reloaded = AppState::from_pool(pool).await.unwrap();
        let configs = reloaded.indexers.lock().unwrap().clone();
        assert_eq!(configs.len(), 1);
        assert_eq!(configs[0].name, "stored");
        assert_eq!(configs[0].kind, IndexerKind::Prowlarr);
    }

    #[test]
    fn selects_by_name_and_kind() {
        let configs = vec![
            IndexerConfig::new("alpha", IndexerKind::Torznab, "http://a"),
            IndexerConfig::new("beta", IndexerKind::Prowlarr, "http://b"),
        ];
        assert_eq!(select_indexers(&configs, Some("alpha")).len(), 1);
        assert_eq!(select_indexers(&configs, Some("prowlarr")).len(), 1);
        assert_eq!(select_indexers(&configs, Some("1")).len(), 1);
        assert_eq!(select_indexers(&configs, None).len(), 2);
    }
}
