//! Sonarr/Radarr-compatible `/api/v3` endpoints.
//!
//! These are thin adapters over the same catalog and history tables the web UI
//! uses, so tools and scripts that expect *arr JSON keep working.

use super::*;

async fn media_rows(s: &AppState, kind: &str) -> Result<Vec<serde_json::Value>, ApiError> {
    let pool = db_pool(s)?;
    let rows = sqlx::query(
        "SELECT id, kind, title, year, path, size, monitor_mode, quality_profile FROM media_items WHERE lower(kind) = lower(?) ORDER BY title COLLATE NOCASE",
    )
    .bind(kind)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<String,_>("id"),
                "title": r.get::<String,_>("title"),
                "year": r.try_get::<i64,_>("year").ok(),
                "path": r.get::<String,_>("path"),
                "sizeOnDisk": r.get::<i64,_>("size"),
                "monitored": r.try_get::<String,_>("monitor_mode").map(|m| m != "none").unwrap_or(true),
                "qualityProfile": r.try_get::<String,_>("quality_profile").ok(),
                "hasFile": std::path::Path::new(&r.get::<String,_>("path")).exists(),
            })
        })
        .collect())
}

pub(crate) async fn v3_movies(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    Ok(Json(json!(media_rows(&s, "Movie").await?)))
}

pub(crate) async fn v3_series(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    Ok(Json(json!(media_rows(&s, "Series").await?)))
}

pub(crate) async fn v3_queue(State(s): State<AppState>) -> Json<serde_json::Value> {
    let client = s.download_client.lock().unwrap().clone();
    let records: Vec<serde_json::Value> = if let Some(client) = client {
        match client.list().await {
            Ok(torrents) => torrents
                .iter()
                .map(|t| {
                    json!({
                        "id": t.hash,
                        "title": t.name,
                        "status": format!("{:?}", t.state),
                        "size": t.size,
                        "sizeleft": ((1.0 - t.progress) * t.size as f64) as u64,
                        "timeleft": format!("{}s", t.eta),
                        "trackedDownloadState": "downloading",
                    })
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    } else {
        s.downloads
            .lock()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(index, url)| {
                json!({
                    "id": index,
                    "title": url,
                    "status": "queued",
                    "trackedDownloadState": "queued",
                })
            })
            .collect()
    };
    let total = records.len();
    Json(json!({ "page": 1, "pageSize": total, "totalRecords": total, "records": records }))
}

#[derive(Deserialize)]
pub(crate) struct CommandReq {
    name: String,
}

pub(crate) async fn v3_command_create(
    State(s): State<AppState>,
    Json(req): Json<CommandReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let pool = db_pool(&s)?;
    let result = sqlx::query("INSERT INTO commands (name, status) VALUES (?, 'queued')")
        .bind(req.name.trim())
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let id = result.last_insert_rowid();
    let lower = req.name.to_ascii_lowercase();
    let mut status = "completed";
    let mut message = None;
    if lower.contains("scan") || lower.contains("rescan") || lower.contains("refresh") {
        let cfg = s
            .config
            .clone()
            .ok_or_else(|| ApiError::bad_request("config not available"))?;
        match crate::media::scan::run(pool, &cfg, false).await {
            Ok(()) => message = Some("scan finished".to_string()),
            Err(error) => {
                status = "failed";
                message = Some(error.to_string());
            }
        }
    }
    sqlx::query(
        "UPDATE commands SET status = ?, message = ?, finished_at = datetime('now') WHERE id = ?",
    )
    .bind(status)
    .bind(&message)
    .bind(id)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"id": id, "name": req.name, "status": status})),
    ))
}

pub(crate) async fn v3_command_list(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT id, name, status, message, created_at, finished_at FROM commands ORDER BY id DESC LIMIT 100")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "name": r.get::<String,_>("name"),
                "status": r.get::<String,_>("status"),
                "message": r.try_get::<String,_>("message").ok(),
                "queued": r.get::<String,_>("created_at"),
                "ended": r.try_get::<String,_>("finished_at").ok(),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn v3_command_get(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row = sqlx::query("SELECT id, name, status, message FROM commands WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("command not found: {id}")))?;
    Ok(Json(json!({
        "id": row.get::<i64,_>("id"),
        "name": row.get::<String,_>("name"),
        "status": row.get::<String,_>("status"),
        "message": row.try_get::<String,_>("message").ok(),
    })))
}

pub(crate) async fn v3_history(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, source, destination, status, reason, created_at FROM imports ORDER BY id DESC LIMIT 100",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "sourceTitle": r.get::<String,_>("source"),
                "destination": r.try_get::<String,_>("destination").ok(),
                "eventType": r.get::<String,_>("status"),
                "message": r.try_get::<String,_>("reason").ok(),
                "date": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn v3_calendar(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, title, year, path, updated_at FROM media_items ORDER BY updated_at DESC LIMIT 100",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<String,_>("id"),
                "title": r.get::<String,_>("title"),
                "year": r.try_get::<i64,_>("year").ok(),
                "path": r.get::<String,_>("path"),
                "date": r.get::<String,_>("updated_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn v3_wanted_missing(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, title, year, path, monitor_mode FROM media_items WHERE monitor_mode != 'none' ORDER BY title COLLATE NOCASE",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let mut items = Vec::new();
    for r in rows {
        let path: String = r.get("path");
        if std::path::Path::new(&path).exists() {
            continue;
        }
        items.push(json!({
            "id": r.get::<String,_>("id"),
            "title": r.get::<String,_>("title"),
            "year": r.try_get::<i64,_>("year").ok(),
            "monitored": true,
        }));
    }
    Ok(Json(json!(items)))
}

pub(crate) async fn v3_system_status() -> Json<serde_json::Value> {
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "appName": "onerarrt",
    }))
}

pub(crate) async fn v3_rootfolder(State(s): State<AppState>) -> Json<serde_json::Value> {
    let roots = s.roots.lock().unwrap().clone();
    let entries = [
        ("movies", roots.movies),
        ("tv", roots.tv),
        ("anime", roots.anime),
        ("music", roots.music),
    ];
    let items: Vec<serde_json::Value> = entries
        .into_iter()
        .filter_map(|(kind, path)| {
            let path = path?;
            let path_str = path.to_string_lossy().to_string();
            Some(json!({
                "id": kind,
                "path": path_str,
                "accessible": path.exists(),
                "freeSpace": 0,
            }))
        })
        .collect();
    Json(json!(items))
}

pub(crate) async fn v3_qualityprofile() -> Json<serde_json::Value> {
    let items: Vec<serde_json::Value> = crate::quality::builtin_profiles()
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(index, profile)| {
            json!({
                "id": index + 1,
                "name": profile.name,
                "cutoff": profile.cutoff.map(|q| q.as_str()),
                "upgradeAllowed": profile.upgrade_allowed,
                "allowed": profile.allowed.iter().map(|q| q.as_str()).collect::<Vec<_>>(),
            })
        })
        .collect();
    Json(json!(items))
}

pub(crate) async fn v3_indexer(State(s): State<AppState>) -> Json<serde_json::Value> {
    let configs = s.indexers.lock().unwrap().clone();
    let items: Vec<serde_json::Value> = configs
        .iter()
        .enumerate()
        .map(|(index, cfg)| {
            json!({
                "id": index + 1,
                "name": cfg.name,
                "implementation": cfg.kind.as_str(),
                "fields": [{ "name": "baseUrl", "value": cfg.url }],
                "enableRss": true,
                "enableInteractiveSearch": true,
            })
        })
        .collect();
    Json(json!(items))
}

pub(crate) async fn v3_tag(State(s): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT id, name FROM tags ORDER BY name")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "label": r.get::<String,_>("name"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn v3_downloadclient(State(s): State<AppState>) -> Json<serde_json::Value> {
    let cfgs = s.download_client_cfgs.lock().unwrap().clone();
    let items: Vec<serde_json::Value> = cfgs
        .iter()
        .enumerate()
        .map(|(index, cfg)| {
            json!({
                "id": index + 1,
                "name": cfg.name,
                "implementation": cfg.kind,
                "enable": true,
                "fields": [
                    { "name": "host", "value": cfg.url },
                    { "name": "category", "value": cfg.category },
                    { "name": "tags", "value": cfg.tags },
                ],
            })
        })
        .collect();
    Json(json!(items))
}
