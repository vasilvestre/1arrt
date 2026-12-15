use super::*;

pub(crate) async fn stats(State(s): State<AppState>) -> Json<serde_json::Value> {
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
    // Health: how stale the newest scan is. julianday does the arithmetic so no
    // timestamp format has to be assumed; a missing or unreadable value is null.
    let days: Option<f64> =
        sqlx::query_scalar("SELECT julianday('now') - julianday(MAX(started_at)) FROM scan_runs")
            .fetch_one(db)
            .await
            .ok()
            .flatten();
    out["days_since_scan"] = json!(days.map(|d| d.max(0.0) as i64));
    Json(out)
}

pub(crate) async fn free_space(State(s): State<AppState>) -> Json<serde_json::Value> {
    let roots = s.roots.lock().unwrap().clone();
    let mut out = Vec::new();
    let entries = [
        ("movies", roots.movies),
        ("tv", roots.tv),
        ("anime", roots.anime),
        ("music", roots.music),
        ("trash", roots.trash),
    ];
    for (kind, path) in entries {
        let Some(path) = path else {
            continue;
        };
        let path_str = path.to_string_lossy().to_string();
        let (free, total) = disk_space_bytes(&path);
        out.push(json!({
            "kind": kind,
            "path": path_str,
            "free_bytes": free,
            "total_bytes": total,
        }));
    }
    Json(json!(out))
}

pub(crate) fn disk_space_bytes(path: &std::path::Path) -> (u64, u64) {
    let free = fs4::available_space(path).unwrap_or(0);
    let total = fs4::total_space(path).unwrap_or(0);
    (free, total)
}

pub(crate) async fn list_history(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, source, destination, mode, status, reason, created_at FROM imports ORDER BY id DESC LIMIT 200",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.try_get::<i64,_>("id").ok(),
                "source": r.try_get::<String,_>("source").ok(),
                "destination": r.try_get::<String,_>("destination").ok(),
                "mode": r.try_get::<String,_>("mode").ok(),
                "status": r.try_get::<String,_>("status").ok(),
                "reason": r.try_get::<String,_>("reason").ok(),
                "created_at": r.try_get::<String,_>("created_at").ok(),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}
pub(crate) async fn list_exclusions(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = crate::db::load_exclusions(pool)
        .await
        .map_err(ApiError::from)?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|(id, pattern, kind)| json!({"id": id, "pattern": pattern, "kind": kind}))
        .collect();
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct ExclusionReq {
    pattern: String,
    #[serde(default)]
    kind: Option<String>,
}

pub(crate) async fn add_exclusion(
    State(s): State<AppState>,
    Json(req): Json<ExclusionReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let pattern = req.pattern.trim().to_string();
    if pattern.is_empty() {
        return Err(ApiError::bad_request("pattern is required"));
    }
    let pool = db_pool(&s)?;
    sqlx::query("INSERT INTO exclusions (pattern, kind) VALUES (?, ?)")
        .bind(&pattern)
        .bind(&req.kind)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "pattern": pattern})),
    ))
}

pub(crate) async fn delete_exclusion(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    let result = sqlx::query("DELETE FROM exclusions WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("exclusion not found: {id}")));
    }
    Ok(StatusCode::OK)
}

#[cfg(feature = "media")]
pub(crate) async fn list_roots(State(s): State<AppState>) -> Json<serde_json::Value> {
    let roots = s.roots.lock().unwrap().clone();
    Json(json!({
        "movies": roots.movies.map(|p| p.to_string_lossy().to_string()),
        "tv": roots.tv.map(|p| p.to_string_lossy().to_string()),
        "anime": roots.anime.map(|p| p.to_string_lossy().to_string()),
        "music": roots.music.map(|p| p.to_string_lossy().to_string()),
        "trash": roots.trash.map(|p| p.to_string_lossy().to_string()),
    }))
}

#[cfg(feature = "media")]
#[derive(Deserialize)]
pub(crate) struct RootsReq {
    movies: Option<String>,
    tv: Option<String>,
    anime: Option<String>,
    music: Option<String>,
    trash: Option<String>,
}

#[cfg(feature = "media")]
pub(crate) async fn save_roots(
    State(mut s): State<AppState>,
    Json(req): Json<RootsReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let pairs = [
        ("movies", req.movies),
        ("tv", req.tv),
        ("anime", req.anime),
        ("music", req.music),
        ("trash", req.trash),
    ];
    for (kind, val) in pairs {
        if let Some(path) = val {
            let path = path.trim().to_string();
            if path.is_empty() {
                crate::db::delete_library_root(pool, kind)
                    .await
                    .map_err(ApiError::from)?;
            } else {
                crate::db::save_library_root(pool, kind, &path)
                    .await
                    .map_err(ApiError::from)?;
            }
        }
    }
    // Reload roots from DB into state.
    if let Ok(db_roots) = crate::db::load_library_roots(pool).await {
        let mut merged = s
            .config
            .as_ref()
            .map(|c| c.roots.clone())
            .unwrap_or_default();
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
        *s.roots.lock().unwrap() = merged.clone();
        if let Some(cfg) = s.config.as_mut() {
            cfg.roots = merged.clone();
        }
        let mut sr = Vec::new();
        if let Some(p) = &merged.movies {
            sr.push(p.clone());
        }
        if let Some(p) = &merged.tv {
            sr.push(p.clone());
        }
        if let Some(p) = &merged.anime {
            sr.push(p.clone());
        }
        if let Some(p) = &merged.music {
            sr.push(p.clone());
        }
        s.scan_roots = sr;
    }
    Ok(Json(json!({"ok": true})))
}

/// Identifies this process: constant while it runs, different after a restart.
/// The UI compares it to know when to offer a reload.
static INSTANCE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    format!("{nanos:x}-{}", std::process::id())
});

pub(crate) async fn version() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "name": "onerarrt",
        "version": env!("CARGO_PKG_VERSION"),
        "git_commit": option_env!("ONERARRT_GIT_COMMIT"),
        "instance": *INSTANCE,
    }))
}

pub(crate) async fn capabilities(State(s): State<AppState>) -> Json<serde_json::Value> {
    #[cfg(feature = "arr")]
    let download_client_configured = s.download_client.lock().unwrap().is_some();
    #[cfg(not(feature = "arr"))]
    let download_client_configured = false;
    #[cfg(feature = "media")]
    let tmdb_configured = s.tmdb_configured();
    #[cfg(not(feature = "media"))]
    let tmdb_configured = false;
    #[cfg(feature = "media")]
    let tvdb_configured = s.tvdb_configured();
    #[cfg(not(feature = "media"))]
    let tvdb_configured = false;
    // The UI reads `capabilities` to hide screens the build does not serve.
    // Keep it in step with the routes registered in `api::router_with_state`.
    Json(serde_json::json!({
        "enabled_features": crate::features::enabled_features(),
        "capabilities": {
            "media": crate::features::enabled(crate::features::MEDIA),
            "arr": crate::features::enabled(crate::features::ARR),
            "platform": crate::features::enabled(crate::features::PLATFORM),
            "rrffmpeg": crate::features::enabled(crate::features::RRFFMPEG),
            "plugins": crate::features::enabled(crate::features::PLUGINS),
            "webhooks_in": crate::features::enabled(crate::features::WEBHOOKS_IN),
        },
        "tmdb_configured": tmdb_configured,
        "tvdb_configured": tvdb_configured,
        "download_client_configured": download_client_configured,
        "completed_downloads": s.completed_downloads.lock().unwrap().clone(),
        "url_base": s.url(""),
    }))
}

#[cfg(feature = "arr")]
pub(crate) async fn debug_config(State(s): State<AppState>) -> Json<serde_json::Value> {
    #[cfg(feature = "arr")]
    let indexers = s.indexers.lock().unwrap().clone();
    #[cfg(not(feature = "arr"))]
    let indexers: Vec<IndexerConfig> = Vec::new();
    #[cfg(feature = "arr")]
    let clients = s.download_client_cfgs.lock().unwrap().clone();
    #[cfg(not(feature = "arr"))]
    let clients: Vec<DownloadClientCfg> = Vec::new();
    #[cfg(feature = "media")]
    let tmdb_configured = s.tmdb_configured();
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
        "pipeline": pipeline_timings(),
    }))
}

#[cfg(feature = "arr")]
fn pipeline_timings() -> serde_json::Value {
    serde_json::json!({
        "stall_after_seconds": crate::download::pipeline::STALL_AFTER.num_seconds(),
        "missing_after_seconds": crate::download::pipeline::MISSING_AFTER.num_seconds(),
    })
}

#[cfg(not(feature = "arr"))]
fn pipeline_timings() -> serde_json::Value {
    serde_json::Value::Null
}

pub(crate) async fn debug_routes() -> Json<serde_json::Value> {
    let routes = vec![
        "GET /healthz",
        "GET /readyz",
        "GET /metrics",
        "GET /api/v1/version",
        "GET /api/v1/update",
        "POST /api/v1/update/install",
        "GET /api/v1/capabilities",
        "GET /api/v1/debug/config",
        "GET /api/v1/settings/access",
        "POST /api/v1/settings/access",
        "POST /api/v1/settings/access/reset",
        "GET /api/v1/settings/metadata",
        "POST /api/v1/settings/metadata",
        "GET /api/v1/settings/transcode",
        "POST /api/v1/settings/transcode",
        "GET /api/v1/debug/routes",
        "GET /api/v1/debug/schema",
        "GET /api/v1/debug/health",
        "GET /api/v1/debug/logs",
        "GET /api/v1/debug/pprof",
        "GET /api/v1/system/performance",
        "POST /api/v1/scan",
        "GET /api/v1/events",
        "GET /api/v1/grabs",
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
        "GET /api/v1/users/{user}/permissions",
        "POST /api/v1/users/{user}/permissions",
        "GET /api/v1/stats",
    ];
    Json(serde_json::json!(routes))
}

pub(crate) async fn debug_schema(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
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

pub(crate) async fn debug_health(State(s): State<AppState>) -> Json<serde_json::Value> {
    let db_ok = if let Some(pool) = &s.db {
        sqlx::query_scalar::<_, i64>("SELECT 1")
            .fetch_one(pool)
            .await
            .is_ok()
    } else {
        false
    };
    let ffmpeg_ok = std::process::Command::new(crate::ffmpeg::program())
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false);
    #[cfg(feature = "media")]
    let tmdb_configured = s.tmdb_configured();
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

#[derive(Deserialize)]
pub(crate) struct LogsQuery {
    /// Case-insensitive exact level match, e.g. "warn" or "ERROR".
    level: Option<String>,
    /// Only the last N buffered lines.
    tail: Option<usize>,
}

/// Admin-only: recent in-process log lines, redacted, from the bounded ring
/// buffer in `crate::logs`. See AGENTS.md: debug output must redact secrets,
/// so every line was already passed through `crate::redact::redact_secrets`
/// before it entered the buffer.
pub(crate) async fn debug_logs(
    user: Option<axum::extract::Extension<crate::auth::CurrentUser>>,
    Query(query): Query<LogsQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // No identity extension means an unauthenticated local install, which is
    // admin-equivalent everywhere else in the API.
    if let Some(axum::extract::Extension(user)) = user
        && !user.is_admin()
    {
        return Err(ApiError::forbidden("admin role required"));
    }
    let lines = crate::logs::LogBuffer::global().snapshot(query.level.as_deref(), query.tail);
    Ok(Json(serde_json::json!(lines)))
}

pub(crate) async fn list_audit(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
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

pub(crate) async fn openapi() -> (
    [(axum::http::header::HeaderName, &'static str); 1],
    &'static str,
) {
    (
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        include_str!("../../docs/openapi.json"),
    )
}

/// Runtime facts relevant to performance tuning, shown on the Performance settings page.
pub(crate) async fn performance() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "allocator": if cfg!(feature = "jemalloc") { "jemalloc" } else { "system" },
        "worker_threads": tokio::runtime::Handle::current().metrics().num_workers(),
    }))
}

pub(crate) async fn debug_pprof() -> (axum::http::StatusCode, &'static str) {
    (
        axum::http::StatusCode::OK,
        "profiling dump unavailable in this build",
    )
}

#[cfg(feature = "media")]
pub(crate) async fn scan_now(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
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
pub(crate) async fn rebuild_index(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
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

/// Server-sent events for the UI: `server` once on connect (who is answering, so a
/// restart is noticed when the stream reconnects), `scan` while a scan runs, and
/// `library` when it ends (or when events were missed), meaning "refetch the catalog",
/// and `grab` for each download step (grabbed, imported, failed).
#[cfg(feature = "media")]
pub(crate) async fn events(
    State(s): State<AppState>,
) -> axum::response::sse::Sse<
    impl tokio_stream::Stream<Item = Result<axum::response::sse::Event, axum::Error>>,
> {
    use axum::response::sse::Event;
    use tokio_stream::StreamExt;
    let hello = Event::default()
        .event("server")
        .data(json!({"instance": *INSTANCE}).to_string());
    let live =
        tokio_stream::wrappers::BroadcastStream::new(s.scan_progress.subscribe()).map(|result| {
            Ok(match result {
                Ok(progress) if progress.status != "done" => Event::default()
                    .event("scan")
                    .json_data(&progress)
                    .unwrap_or_default(),
                _ => Event::default().event("library").data("{}"),
            })
        });
    // `grab` carries the pipeline's transitions (grabbed, imported, failed).
    #[cfg(feature = "arr")]
    let live = live.merge(
        tokio_stream::wrappers::BroadcastStream::new(s.pipeline.subscribe())
            .filter_map(|event| event.ok())
            .map(|event| {
                Ok(Event::default()
                    .event("grab")
                    .json_data(&event)
                    .unwrap_or_default())
            }),
    );
    axum::response::sse::Sse::new(tokio_stream::once(Ok(hello)).chain(live))
        .keep_alive(axum::response::sse::KeepAlive::default())
}

pub(crate) fn items_json(rows: &[sqlx::sqlite::SqliteRow], language: &str) -> serde_json::Value {
    json!(
        rows.iter()
            .map(|r| json!({
                "id": r.get::<String, _>("id"),
                "kind": r.get::<String, _>("kind"),
                "title": r
                    .try_get::<Option<String>, _>("metadata_json")
                    .ok()
                    .flatten()
                    .and_then(|meta| crate::domain::languages::localized_title(&meta, language))
                    .unwrap_or_else(|| r.get("title")),
                "year": r.try_get::<i64, _>("year").ok(),
                "path": r.get::<String, _>("path"),
                "size": r.get::<i64, _>("size"),
                "mtime": r.get::<String, _>("mtime"),
                "monitor_mode": r.try_get::<String, _>("monitor_mode").unwrap_or_else(|_| "all".to_string()),
                "quality_profile": r.try_get::<String, _>("quality_profile").ok(),
                "resume_seconds": r.try_get::<f64, _>("resume_seconds").unwrap_or(0.0),
                "watched": r.try_get::<i64, _>("watched").unwrap_or(0) != 0,
                "played_at": r.try_get::<String, _>("played_at").ok(),
                "season": r.try_get::<i64, _>("season").ok(),
                "episode": r.try_get::<i64, _>("episode").ok(),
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

    #[tokio::test]
    async fn version_reports_a_stable_instance_id() {
        let first = version().await.0["instance"].clone();
        let second = version().await.0["instance"].clone();
        assert!(first.as_str().is_some_and(|id| !id.is_empty()));
        assert_eq!(
            first, second,
            "the id must not change while the process runs"
        );
    }

    #[cfg(feature = "media")]
    #[tokio::test]
    async fn events_stream_starts_with_the_server_instance() {
        use tokio_stream::StreamExt;
        let response = router()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/events")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let first = response.into_body().into_data_stream().next().await;
        let frame = String::from_utf8(first.unwrap().unwrap().to_vec()).unwrap();
        assert!(frame.contains("event: server"), "{frame}");
        assert!(frame.contains(&**INSTANCE), "{frame}");
    }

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

#[cfg(feature = "media")]
pub(crate) async fn hwaccel_capabilities() -> Json<serde_json::Value> {
    Json(serde_json::to_value(crate::media::hwaccel::detect()).unwrap_or_default())
}

/// Settings > Transcoding: what is saved, what runs, and what this machine offers.
#[cfg(feature = "media")]
pub(crate) async fn get_transcode_settings() -> Json<serde_json::Value> {
    use crate::media::streaming;
    let saved = streaming::transcode_settings();
    let active = streaming::detect_encoder();
    let options: Vec<&str> = crate::media::hwaccel::detect()
        .available
        .iter()
        .map(|accel| accel.encoder())
        .collect();
    Json(serde_json::json!({
        "encoder": saved.encoder,
        "vaapi_device": saved.vaapi_device,
        "active": active.name,
        "hardware": active.hardware,
        "options": options,
        "transcode_dir": streaming::transcode_base(),
    }))
}

/// Save the transcode settings; sessions started afterwards use them.
#[cfg(feature = "media")]
pub(crate) async fn save_transcode_settings(
    State(s): State<AppState>,
    Json(body): Json<crate::media::streaming::TranscodeSettings>,
) -> Result<Json<serde_json::Value>, ApiError> {
    use crate::media::hwaccel::HwAccel;
    let known = [
        HwAccel::Vaapi,
        HwAccel::Qsv,
        HwAccel::Nvenc,
        HwAccel::VideoToolbox,
        HwAccel::Amf,
        HwAccel::Software,
    ];
    let encoder = body.encoder.trim();
    if !encoder.is_empty() && !known.iter().any(|accel| accel.encoder() == encoder) {
        return Err(ApiError::bad_request(format!("unknown encoder {encoder}")));
    }
    let settings = crate::media::streaming::TranscodeSettings {
        encoder: encoder.to_string(),
        vaapi_device: body.vaapi_device.trim().to_string(),
    };
    let value = serde_json::to_string(&settings).unwrap_or_default();
    sqlx::query(
        "INSERT INTO settings (key, value, updated_at) VALUES ('transcode', ?, datetime('now'))
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(value)
    .execute(db_pool(&s)?)
    .await
    .map_err(|error| ApiError::from(db_error(error)))?;
    crate::media::streaming::set_transcode_settings(settings);
    Ok(get_transcode_settings().await)
}

#[cfg(feature = "media")]
pub(crate) async fn encoder_capabilities() -> Json<serde_json::Value> {
    let encoder = crate::media::streaming::detect_encoder();
    let hw = crate::media::hwaccel::detect();
    Json(serde_json::json!({
        "encoder": encoder.name,
        "hardware": encoder.hardware,
        "decode_backend": encoder.hwaccel().as_str(),
        "available": hw.available,
        "preferred": hw.preferred,
    }))
}

/// `debug_logs` has no `arr`/`media` dependency, so unlike the rest of this
/// file's tests these run under every feature combination.
#[cfg(test)]
mod debug_logs_tests {
    use super::*;
    use crate::auth::CurrentUser;
    use crate::logs::{LogBuffer, LogLine};
    use axum::extract::Extension;

    fn admin() -> CurrentUser {
        CurrentUser {
            id: Some("alice".to_string()),
            name: "alice".to_string(),
            role: "admin".to_string(),
        }
    }

    fn plain_user() -> CurrentUser {
        CurrentUser {
            id: Some("bob".to_string()),
            name: "bob".to_string(),
            role: "user".to_string(),
        }
    }

    fn line(message: &str) -> LogLine {
        LogLine {
            timestamp: "2024-01-01T00:00:00Z".to_string(),
            level: "INFO".to_string(),
            target: "test".to_string(),
            message: message.to_string(),
        }
    }

    #[tokio::test]
    async fn non_admin_is_forbidden() {
        let result = debug_logs(
            Some(Extension(plain_user())),
            Query(LogsQuery {
                level: None,
                tail: None,
            }),
        )
        .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn admin_sees_a_redacted_buffered_secret() {
        let marker = "debug_logs_tests_marker";
        LogBuffer::global().push_for_test(line(&format!(
            "{marker} request failed: {}",
            crate::redact::redact_url("https://indexer.example/api?apikey=deadbeef1234&t=search")
        )));
        let response = debug_logs(
            Some(Extension(admin())),
            Query(LogsQuery {
                level: None,
                tail: None,
            }),
        )
        .await
        .expect("admin can read logs");
        let body = response.0.to_string();
        assert!(body.contains(marker), "{body}");
        assert!(!body.contains("deadbeef1234"), "{body}");
        assert!(body.contains("apikey=REDACTED"), "{body}");
    }
}
