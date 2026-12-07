pub mod extras;

#[cfg(feature = "arr")]
pub mod cutoff;

#[cfg(feature = "media")]
pub mod metadata;

#[cfg(feature = "media")]
pub mod playback;

#[cfg(feature = "media")]
pub mod subtitles;

use super::*;

#[cfg(feature = "arr")]
pub(crate) use cutoff::*;
pub(crate) use extras::*;
#[cfg(feature = "media")]
pub(crate) use metadata::*;
#[cfg(feature = "media")]
pub(crate) use playback::*;
#[cfg(feature = "media")]
pub(crate) use subtitles::*;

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

pub(crate) async fn list_items(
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

pub(crate) async fn list_latest(State(s): State<AppState>) -> Json<serde_json::Value> {
    let Some(db) = &s.db else {
        return Json(json!([]));
    };
    let rows = sqlx::query(item_select!("ORDER BY m.updated_at DESC LIMIT 12"))
        .fetch_all(db)
        .await
        .unwrap_or_default();
    Json(items_json(&rows))
}

pub(crate) async fn get_item(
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

pub(crate) async fn set_monitor_mode(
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

pub(crate) async fn identify_item(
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

pub(crate) async fn bulk_edit_items(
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

pub(crate) async fn delete_item(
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
