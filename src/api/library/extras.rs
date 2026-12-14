use super::*;

pub(crate) async fn list_tags(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT id, name FROM tags ORDER BY name")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| json!({"id": r.get::<i64,_>("id"), "name": r.get::<String,_>("name")}))
        .collect();
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct TagReq {
    name: String,
}

pub(crate) async fn create_tag(
    State(s): State<AppState>,
    Json(req): Json<TagReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let name = req.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::bad_request("tag name is required"));
    }
    let pool = db_pool(&s)?;
    sqlx::query("INSERT OR IGNORE INTO tags (name) VALUES (?)")
        .bind(&name)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let id: i64 = sqlx::query_scalar("SELECT id FROM tags WHERE name = ?")
        .bind(&name)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((StatusCode::CREATED, Json(json!({"id": id, "name": name}))))
}

pub(crate) async fn delete_tag(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM tags WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

pub(crate) async fn list_item_tags(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT t.id, t.name FROM tags t JOIN item_tags it ON it.tag_id = t.id WHERE it.item_id = ? ORDER BY t.name",
    )
    .bind(&id)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| json!({"id": r.get::<i64,_>("id"), "name": r.get::<String,_>("name")}))
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn add_item_tag(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<TagReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let pool = db_pool(&s)?;
    // ensure tag exists
    sqlx::query("INSERT OR IGNORE INTO tags (name) VALUES (?)")
        .bind(&req.name)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let tag_id: i64 = sqlx::query_scalar("SELECT id FROM tags WHERE name = ?")
        .bind(&req.name)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    sqlx::query("INSERT OR IGNORE INTO item_tags (item_id, tag_id) VALUES (?, ?)")
        .bind(&id)
        .bind(tag_id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "tag_id": tag_id})),
    ))
}

pub(crate) async fn remove_item_tag(
    State(s): State<AppState>,
    Path((id, tag_id)): Path<(String, i64)>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM item_tags WHERE item_id = ? AND tag_id = ?")
        .bind(&id)
        .bind(tag_id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

#[derive(Deserialize)]
pub(crate) struct ProfileReq {
    profile: String,
}

pub(crate) async fn set_item_profile(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ProfileReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    let result = sqlx::query("UPDATE media_items SET quality_profile = ? WHERE id = ?")
        .bind(&req.profile)
        .bind(&id)
        .execute(db)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("item not found: {id}")));
    }
    Ok(Json(
        json!({"ok": true, "id": id, "quality_profile": req.profile}),
    ))
}

#[derive(Deserialize)]
pub(crate) struct PlaybackReq {
    #[serde(default)]
    position_seconds: f64,
    #[serde(default)]
    watched: bool,
}

pub(crate) async fn get_playback(
    State(s): State<AppState>,
    Path(id): Path<String>,
    guest: Option<Extension<crate::guest::GuestContext>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    if let Some(Extension(guest)) = guest {
        let row = sqlx::query(
            "SELECT position_seconds, watched, updated_at FROM guest_progress
             WHERE session_id = ? AND item_id = ?",
        )
        .bind(&guest.session_id)
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        return match row {
            Some(r) => Ok(Json(json!({
                "item_id": id,
                "position_seconds": r.get::<f64,_>("position_seconds"),
                "watched": r.get::<i64,_>("watched") != 0,
                "updated_at": r.get::<String,_>("updated_at"),
            }))),
            None => Ok(Json(
                json!({"item_id": id, "position_seconds": 0.0, "watched": false}),
            )),
        };
    }
    let row = sqlx::query(
        "SELECT position_seconds, watched, updated_at FROM playback_state WHERE item_id = ?",
    )
    .bind(&id)
    .fetch_optional(db)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    match row {
        Some(r) => Ok(Json(json!({
            "item_id": id,
            "position_seconds": r.get::<f64,_>("position_seconds"),
            "watched": r.get::<i64,_>("watched") != 0,
            "updated_at": r.get::<String,_>("updated_at"),
        }))),
        None => Ok(Json(
            json!({"item_id": id, "position_seconds": 0.0, "watched": false}),
        )),
    }
}

pub(crate) async fn set_playback(
    State(s): State<AppState>,
    Path(id): Path<String>,
    guest: Option<Extension<crate::guest::GuestContext>>,
    Json(req): Json<PlaybackReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    if let Some(Extension(guest)) = guest {
        crate::guest::set_progress(
            db,
            &guest.session_id,
            &id,
            req.position_seconds,
            req.watched,
        )
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        return Ok(Json(json!({"ok": true, "item_id": id})));
    }
    sqlx::query(
        "INSERT INTO playback_state (item_id, position_seconds, watched, updated_at) VALUES (?, ?, ?, datetime('now'))
         ON CONFLICT(item_id) DO UPDATE SET position_seconds=excluded.position_seconds, watched=excluded.watched, updated_at=datetime('now')",
    )
    .bind(&id)
    .bind(req.position_seconds)
    .bind(if req.watched { 1i64 } else { 0i64 })
    .execute(db)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(json!({"ok": true, "item_id": id})))
}

#[derive(Deserialize)]
pub(crate) struct IssueReq {
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    item_id: Option<String>,
    #[serde(default)]
    created_by: Option<String>,
}

pub(crate) async fn list_issues(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT id, item_id, title, description, status, created_by, created_at FROM issues ORDER BY id DESC")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "item_id": r.try_get::<String,_>("item_id").ok(),
                "title": r.get::<String,_>("title"),
                "description": r.try_get::<String,_>("description").ok(),
                "status": r.get::<String,_>("status"),
                "created_by": r.get::<String,_>("created_by"),
                "created_at": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn create_issue(
    State(s): State<AppState>,
    Json(req): Json<IssueReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.title.trim().is_empty() {
        return Err(ApiError::bad_request("title is required"));
    }
    let pool = db_pool(&s)?;
    let result = sqlx::query(
        "INSERT INTO issues (item_id, title, description, created_by) VALUES (?, ?, ?, ?)",
    )
    .bind(&req.item_id)
    .bind(req.title.trim())
    .bind(&req.description)
    .bind(req.created_by.as_deref().unwrap_or("anonymous"))
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn list_wanted(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Ok(Json(json!([])));
    };
    let rows = sqlx::query(
        "SELECT id, kind, title, year, path, size, mtime, monitor_mode FROM media_items WHERE monitor_mode != 'none' ORDER BY title COLLATE NOCASE",
    )
    .fetch_all(db)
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
            "kind": r.get::<String,_>("kind"),
            "title": r.get::<String,_>("title"),
            "year": r.try_get::<i64,_>("year").ok(),
            "path": path,
            "monitor_mode": r.try_get::<String,_>("monitor_mode").unwrap_or_else(|_| "all".to_string()),
        }));
    }
    Ok(Json(json!(items)))
}

pub(crate) async fn list_calendar(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Ok(Json(json!([])));
    };
    let rows = sqlx::query(
        "SELECT id, kind, title, year, path, updated_at FROM media_items ORDER BY updated_at DESC LIMIT 200",
    )
    .fetch_all(db)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<String,_>("id"),
                "kind": r.get::<String,_>("kind"),
                "title": r.get::<String,_>("title"),
                "year": r.try_get::<i64,_>("year").ok(),
                "path": r.get::<String,_>("path"),
                "date": r.try_get::<String,_>("updated_at").ok(),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct NotificationReq {
    name: String,
    url: String,
    #[serde(default)]
    events: Vec<String>,
}

pub(crate) async fn list_notifications(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows =
        sqlx::query("SELECT id, name, url, events, created_at FROM notifications ORDER BY id")
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "name": r.get::<String,_>("name"),
                "url": r.get::<String,_>("url"),
                "events": r.get::<String,_>("events"),
                "created_at": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn add_notification(
    State(s): State<AppState>,
    Json(req): Json<NotificationReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() || req.url.trim().is_empty() {
        return Err(ApiError::bad_request("name and url are required"));
    }
    let pool = db_pool(&s)?;
    let events = serde_json::to_string(&req.events).unwrap_or_else(|_| "[]".to_string());
    let result = sqlx::query("INSERT INTO notifications (name, url, events) VALUES (?, ?, ?)")
        .bind(req.name.trim())
        .bind(req.url.trim())
        .bind(&events)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_notification(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM notifications WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

pub(crate) async fn list_item_subtitles(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Ok(Json(json!([])));
    };
    let row = sqlx::query("SELECT path FROM media_items WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let Some(row) = row else {
        return Err(ApiError::not_found(format!("item not found: {id}")));
    };
    let path: String = row.get("path");
    let parent = std::path::Path::new(&path)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let pattern = format!("{}%", parent);
    let rows = sqlx::query("SELECT id, path, language, format FROM subtitles WHERE path LIKE ?")
        .bind(&pattern)
        .fetch_all(db)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "path": r.get::<String,_>("path"),
                "language": r.try_get::<String,_>("language").ok(),
                "format": r.try_get::<String,_>("format").ok(),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn list_subtitles(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Ok(Json(json!([])));
    };
    let rows =
        sqlx::query("SELECT id, path, language, format FROM subtitles ORDER BY id DESC LIMIT 500")
            .fetch_all(db)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "path": r.get::<String,_>("path"),
                "language": r.try_get::<String,_>("language").ok(),
                "format": r.try_get::<String,_>("format").ok(),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct ScheduledTaskReq {
    name: String,
    #[serde(default = "default_task_kind")]
    kind: String,
    #[serde(default = "default_interval")]
    interval_seconds: i64,
}

pub(crate) fn default_task_kind() -> String {
    "scan".to_string()
}
pub(crate) fn default_interval() -> i64 {
    3600
}

pub(crate) async fn list_scheduled_tasks(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT id, name, kind, interval_seconds, enabled, last_run, created_at, datetime(COALESCE(last_run, created_at), '+' || interval_seconds || ' seconds') AS next_run FROM scheduled_tasks ORDER BY id")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "name": r.get::<String,_>("name"),
                "kind": r.get::<String,_>("kind"),
                "interval_seconds": r.get::<i64,_>("interval_seconds"),
                "enabled": r.get::<i64,_>("enabled") != 0,
                "last_run": r.try_get::<String,_>("last_run").ok(),
                "next_run": r.try_get::<String,_>("next_run").ok(),
                "created_at": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn add_scheduled_task(
    State(s): State<AppState>,
    Json(req): Json<ScheduledTaskReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let pool = db_pool(&s)?;
    let result =
        sqlx::query("INSERT INTO scheduled_tasks (name, kind, interval_seconds) VALUES (?, ?, ?)")
            .bind(req.name.trim())
            .bind(&req.kind)
            .bind(req.interval_seconds)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_scheduled_task(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM scheduled_tasks WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

#[derive(Deserialize)]
pub(crate) struct CollectionReq {
    name: String,
    #[serde(default)]
    tmdb_id: Option<i64>,
}

pub(crate) async fn list_collections(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT id, name, tmdb_id, created_at FROM collections ORDER BY name")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "name": r.get::<String,_>("name"),
                "tmdb_id": r.try_get::<i64,_>("tmdb_id").ok(),
                "created_at": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn create_collection(
    State(s): State<AppState>,
    Json(req): Json<CollectionReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let pool = db_pool(&s)?;
    let result = sqlx::query("INSERT INTO collections (name, tmdb_id) VALUES (?, ?)")
        .bind(req.name.trim())
        .bind(req.tmdb_id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_collection(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM collections WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

#[derive(Deserialize)]
pub(crate) struct CollectionItemReq {
    item_id: String,
}

pub(crate) async fn add_collection_item(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<CollectionItemReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("INSERT OR IGNORE INTO collection_items (collection_id, item_id) VALUES (?, ?)")
        .bind(id)
        .bind(&req.item_id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((StatusCode::CREATED, Json(json!({"ok": true}))))
}

#[derive(Deserialize)]
pub(crate) struct StudioReq {
    name: String,
}

pub(crate) async fn list_studios(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT id, name, created_at FROM studios ORDER BY name")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| json!({"id": r.get::<i64,_>("id"), "name": r.get::<String,_>("name"), "created_at": r.get::<String,_>("created_at")}))
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn create_studio(
    State(s): State<AppState>,
    Json(req): Json<StudioReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let pool = db_pool(&s)?;
    let result = sqlx::query("INSERT OR IGNORE INTO studios (name) VALUES (?)")
        .bind(req.name.trim())
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_studio(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM studios WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

#[derive(Deserialize)]
pub(crate) struct ImportListReq {
    name: String,
    #[serde(default = "default_import_list_kind")]
    kind: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    api_key: Option<String>,
}

pub(crate) fn default_import_list_kind() -> String {
    "tmdb".to_string()
}

pub(crate) async fn list_import_lists(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, name, kind, url, api_key, enabled, created_at FROM import_lists ORDER BY name",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "name": r.get::<String,_>("name"),
                "kind": r.get::<String,_>("kind"),
                "url": r.try_get::<String,_>("url").ok(),
                "has_api_key": r.try_get::<Option<String>,_>("api_key").ok().flatten().is_some(),
                "enabled": r.get::<i64,_>("enabled") != 0,
                "created_at": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn add_import_list(
    State(s): State<AppState>,
    Json(req): Json<ImportListReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let pool = db_pool(&s)?;
    let result =
        sqlx::query("INSERT INTO import_lists (name, kind, url, api_key) VALUES (?, ?, ?, ?)")
            .bind(req.name.trim())
            .bind(&req.kind)
            .bind(&req.url)
            .bind(&req.api_key)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_import_list(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM import_lists WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

#[derive(Deserialize)]
pub(crate) struct ReleaseProfileReq {
    name: String,
    #[serde(default)]
    required: Vec<String>,
    #[serde(default)]
    ignored: Vec<String>,
    #[serde(default)]
    preferred: Vec<String>,
}

pub(crate) async fn list_release_profiles(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT id, name, required, ignored, preferred, created_at FROM release_profiles ORDER BY name")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "name": r.get::<String,_>("name"),
                "required": r.get::<String,_>("required"),
                "ignored": r.get::<String,_>("ignored"),
                "preferred": r.get::<String,_>("preferred"),
                "created_at": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn add_release_profile(
    State(s): State<AppState>,
    Json(req): Json<ReleaseProfileReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let pool = db_pool(&s)?;
    let required = serde_json::to_string(&req.required).unwrap_or_else(|_| "[]".to_string());
    let ignored = serde_json::to_string(&req.ignored).unwrap_or_else(|_| "[]".to_string());
    let preferred = serde_json::to_string(&req.preferred).unwrap_or_else(|_| "[]".to_string());
    let result = sqlx::query(
        "INSERT INTO release_profiles (name, required, ignored, preferred) VALUES (?, ?, ?, ?)",
    )
    .bind(req.name.trim())
    .bind(&required)
    .bind(&ignored)
    .bind(&preferred)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_release_profile(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM release_profiles WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

#[cfg(feature = "arr")]
pub(crate) async fn sync_import_list(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row = sqlx::query("SELECT name, kind, url, api_key FROM import_lists WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("import list not found: {id}")))?;
    let name: String = row.get("name");
    let kind: String = row.get("kind");
    let url: Option<String> = row.try_get("url").ok();
    let api_key: Option<String> = row.try_get::<Option<String>, _>("api_key").ok().flatten();
    let url = url
        .filter(|u| !u.trim().is_empty())
        .ok_or_else(|| ApiError::bad_request(format!("import list '{name}' has no url")))?;
    let client = reqwest::Client::new();
    let mut request = client.get(&url);
    if kind.eq_ignore_ascii_case("trakt") {
        if let Some(key) = &api_key {
            request = request
                .header("trakt-api-key", key)
                .header("trakt-api-version", "2");
        }
    } else if kind.eq_ignore_ascii_case("tmdb")
        && let Some(key) = &api_key
    {
        let mut parsed = reqwest::Url::parse(&url)
            .map_err(|e| ApiError::from(Error::Other(format!("bad url: {e}"))))?;
        parsed.query_pairs_mut().append_pair("api_key", key);
        request = client.get(parsed);
    }
    let resp = request
        .send()
        .await
        .map_err(|e| ApiError::from(Error::Other(format!("fetch failed: {e}"))))?;
    let body = resp
        .text()
        .await
        .map_err(|e| ApiError::from(Error::Other(format!("read failed: {e}"))))?;
    let entries = if kind.eq_ignore_ascii_case("tmdb") {
        crate::import::import_lists::parse_tmdb(&body)
    } else if kind.eq_ignore_ascii_case("trakt") {
        crate::import::import_lists::parse_trakt(&body)
    } else {
        crate::import::import_lists::parse(&body)
    };
    let parsed = entries.len();
    let mut created = 0i64;
    for entry in entries {
        let exists: Option<i64> =
            sqlx::query_scalar("SELECT id FROM requests WHERE lower(title) = lower(?) LIMIT 1")
                .bind(&entry.title)
                .fetch_optional(pool)
                .await
                .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        if exists.is_some() {
            continue;
        }
        sqlx::query(
            "INSERT INTO requests (title, year, kind, status, requested_by) VALUES (?, ?, ?, 'pending', 'import-list')",
        )
        .bind(&entry.title)
        .bind(entry.year)
        .bind(&entry.kind)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        created += 1;
    }
    Ok(Json(
        json!({"ok": true, "id": id, "parsed": parsed, "created": created}),
    ))
}

#[cfg(feature = "media")]
#[derive(Deserialize)]
pub(crate) struct ManualImportReq {
    source: String,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    year: Option<i32>,
    #[serde(default)]
    season: Option<i32>,
    #[serde(default)]
    episode: Option<i32>,
    #[serde(default)]
    episodes: Vec<i32>,
}

#[cfg(feature = "media")]
pub(crate) async fn manual_import(
    State(s): State<AppState>,
    Json(req): Json<ManualImportReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let source = std::path::PathBuf::from(req.source.trim());
    if !source.is_file() {
        return Err(ApiError::bad_request(format!(
            "source is not a file: {}",
            source.display()
        )));
    }
    let kind_name = req.kind.as_deref().unwrap_or("movie").to_ascii_lowercase();
    let (kind, root) = {
        let roots = s.roots.lock().unwrap().clone();
        match kind_name.as_str() {
            "series" | "tv" => (crate::domain::MediaKind::Series, roots.tv.clone()),
            "anime" => (crate::domain::MediaKind::Anime, roots.anime.clone()),
            "music" => (crate::domain::MediaKind::Music, roots.music.clone()),
            _ => (crate::domain::MediaKind::Movie, roots.movies.clone()),
        }
    };
    let root = root.ok_or_else(|| {
        ApiError::bad_request(format!("no library root configured for {kind_name}"))
    })?;
    let title = req
        .title
        .or_else(|| source.file_stem().map(|s| s.to_string_lossy().to_string()))
        .filter(|t| !t.trim().is_empty())
        .ok_or_else(|| ApiError::bad_request("cannot derive a title"))?;
    let mut metadata = crate::import::importer::ImportMetadata {
        title: title.clone(),
        year: req.year,
        ..Default::default()
    };
    if matches!(
        kind,
        crate::domain::MediaKind::Series | crate::domain::MediaKind::Anime
    ) {
        metadata.series_title = Some(title.clone());
        metadata.season = req.season.or(Some(1));
        metadata.episodes = if req.episodes.is_empty() {
            vec![req.episode.unwrap_or(1)]
        } else {
            req.episodes.clone()
        };
    }
    let pool = db_pool(&s)?;
    let trash = s.roots.lock().unwrap().trash.clone();
    let import = crate::import::importer::ImportRequest {
        source: &source,
        root: &root,
        kind,
        metadata: &metadata,
        mode: crate::import::Mode::HardlinkPreferred,
        trash_root: trash.as_deref(),
        trash_on_failure: false,
        dry_run: false,
    };
    let report = crate::import::importer::import_and_record(pool, &import).await;
    if matches!(
        report.status,
        crate::import::importer::ImportStatus::Imported
            | crate::import::importer::ImportStatus::Duplicate
    ) && matches!(
        kind,
        crate::domain::MediaKind::Series | crate::domain::MediaKind::Anime
    ) && !req.episodes.is_empty()
    {
        let file = report.destination.as_deref().unwrap_or(&source);
        let parent = file.parent().unwrap_or(file);
        let series_id = crate::domain::MediaItem::stable_id(&parent.to_string_lossy()).to_string();
        let season = req.season.unwrap_or(1);
        let display_title = Some(title.clone());
        for episode in &req.episodes {
            let title = display_title
                .clone()
                .map(|name| format!("{name} S{season:02}E{episode:02}"))
                .unwrap_or_else(|| format!("Episode {episode}"));
            let episode_id = crate::domain::MediaItem::stable_id(&format!(
                "{}:{}:{}",
                file.to_string_lossy(),
                season,
                episode
            ));
            let _ = sqlx::query(
                "INSERT OR IGNORE INTO episodes (id, series_id, season, episode, title, path) VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(episode_id.to_string())
            .bind(&series_id)
            .bind(season)
            .bind(episode)
            .bind(&title)
            .bind(file.to_string_lossy().to_string())
            .execute(pool)
            .await;
        }
    }
    Ok(Json(json!({
        "source": report.source,
        "destination": report.destination,
        "status": report.status.as_str(),
        "reason": report.reason,
        "episodes": req.episodes.len(),
    })))
}

#[cfg(feature = "media")]
pub(crate) async fn import_failures(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, source, destination, reason, created_at FROM imports WHERE status = 'failed' ORDER BY id DESC LIMIT 200",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "source": r.get::<String,_>("source"),
                "destination": r.try_get::<String,_>("destination").ok(),
                "reason": r.try_get::<String,_>("reason").ok(),
                "created_at": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

#[cfg(feature = "media")]
pub(crate) async fn orphan_scan(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT path FROM media_items")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let indexed: std::collections::HashSet<String> =
        rows.iter().map(|r| r.get::<String, _>("path")).collect();
    let roots = {
        let r = s.roots.lock().unwrap().clone();
        [r.movies, r.tv, r.anime, r.music]
    };
    let mut orphans = Vec::new();
    for root in roots.into_iter().flatten() {
        if !root.exists() {
            continue;
        }
        for entry in walkdir::WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(
                ext.as_str(),
                "mkv"
                    | "mp4"
                    | "avi"
                    | "mov"
                    | "webm"
                    | "m4v"
                    | "ts"
                    | "flac"
                    | "mp3"
                    | "m4a"
                    | "ogg"
            ) {
                continue;
            }
            let path_str = path.to_string_lossy().to_string();
            if indexed.contains(&path_str) {
                continue;
            }
            orphans.push(json!({
                "path": path_str,
                "size": entry.metadata().map(|m| m.len()).unwrap_or(0),
            }));
            if orphans.len() >= 1000 {
                break;
            }
        }
    }
    let count = orphans.len();
    Ok(Json(json!({ "count": count, "orphans": orphans })))
}

#[derive(Deserialize)]
pub(crate) struct ItemPathReq {
    path: String,
}

pub(crate) async fn set_item_path(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ItemPathReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let path = req.path.trim().to_string();
    if path.is_empty() {
        return Err(ApiError::bad_request("path is required"));
    }
    let pool = db_pool(&s)?;
    let result = sqlx::query(
        "UPDATE media_items SET target_path = ?, updated_at = datetime('now') WHERE id = ?",
    )
    .bind(&path)
    .bind(&id)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("item not found: {id}")));
    }
    Ok(Json(json!({"ok": true, "id": id, "target_path": path})))
}

fn normalize_title(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub(crate) async fn list_crossseeds(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, info_hash, item_id, name, status, created_at FROM cross_seeds ORDER BY id DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "info_hash": r.get::<String,_>("info_hash"),
                "item_id": r.try_get::<String,_>("item_id").ok(),
                "name": r.try_get::<String,_>("name").ok(),
                "status": r.get::<String,_>("status"),
                "created_at": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct CrossSeedReq {
    info_hash: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    item_id: Option<String>,
}

pub(crate) async fn detect_crossseed(
    State(s): State<AppState>,
    Json(req): Json<CrossSeedReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let info_hash = req.info_hash.trim().to_ascii_lowercase();
    if info_hash.is_empty() {
        return Err(ApiError::bad_request("info_hash is required"));
    }
    let pool = db_pool(&s)?;
    let mut matches = Vec::new();
    if let Some(item_id) = req.item_id.as_deref().filter(|v| !v.trim().is_empty()) {
        let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM media_items WHERE id = ?")
            .bind(item_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        if exists.is_some() {
            matches.push(item_id.to_string());
        }
    } else if let Some(name) = req.name.as_deref() {
        let target = normalize_title(name);
        if target.len() >= 3 {
            let rows = sqlx::query("SELECT id, title FROM media_items")
                .fetch_all(pool)
                .await
                .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
            for row in rows {
                let title = normalize_title(&row.get::<String, _>("title"));
                if title.len() >= 3 && target.contains(&title) {
                    matches.push(row.get::<String, _>("id"));
                }
            }
        }
    }
    for item_id in &matches {
        sqlx::query(
            "INSERT OR IGNORE INTO cross_seeds (info_hash, item_id, name) VALUES (?, ?, ?)",
        )
        .bind(&info_hash)
        .bind(item_id)
        .bind(&req.name)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "info_hash": info_hash, "matches": matches})),
    ))
}

pub(crate) async fn delete_crossseed(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM cross_seeds WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

#[derive(Deserialize)]
pub(crate) struct AddItemReq {
    title: String,
    #[serde(default)]
    year: Option<i64>,
    #[serde(default = "default_add_kind")]
    kind: String,
    #[serde(default)]
    tmdb_id: Option<i64>,
    #[serde(default)]
    quality_profile: Option<String>,
}

pub(crate) fn default_add_kind() -> String {
    "movie".to_string()
}

pub(crate) async fn add_item(
    State(s): State<AppState>,
    Json(req): Json<AddItemReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let title = req.title.trim().to_string();
    if title.is_empty() {
        return Err(ApiError::bad_request("title is required"));
    }
    let kind = match req.kind.to_ascii_lowercase().as_str() {
        "series" | "tv" => "Series",
        "anime" => "Anime",
        _ => "Movie",
    };
    let pool = db_pool(&s)?;
    let seed = req
        .tmdb_id
        .map(|id| format!("tmdb:{id}"))
        .unwrap_or_else(|| format!("{kind}:{title}:{}", req.year.unwrap_or_default()));
    let id = uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_URL, seed.as_bytes()).to_string();
    let path = format!("pending:{id}");
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime, monitor_mode, quality_profile)
         VALUES (?, ?, ?, ?, ?, 0, datetime('now'), 'all', ?)
         ON CONFLICT(path) DO UPDATE SET title=excluded.title, year=excluded.year, quality_profile=excluded.quality_profile, updated_at=datetime('now')",
    )
    .bind(&id)
    .bind(kind)
    .bind(&title)
    .bind(req.year)
    .bind(&path)
    .bind(&req.quality_profile)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "kind": kind,
            "title": title,
            "year": req.year,
            "path": path,
            "monitor_mode": "all",
            "quality_profile": req.quality_profile,
        })),
    ))
}

#[derive(Deserialize)]
pub(crate) struct MoveItemReq {
    destination: String,
}

pub(crate) async fn move_item(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<MoveItemReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let destination = std::path::PathBuf::from(req.destination.trim());
    if destination.as_os_str().is_empty() {
        return Err(ApiError::bad_request("destination is required"));
    }
    let pool = db_pool(&s)?;
    let path: Option<String> = sqlx::query_scalar("SELECT path FROM media_items WHERE id = ?")
        .bind(&id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let path = path.ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    let source = std::path::PathBuf::from(&path);
    if !source.is_file() {
        return Err(ApiError::bad_request(format!(
            "source file is missing: {}",
            source.display()
        )));
    }
    if destination.exists() {
        return Err(ApiError::bad_request(format!(
            "destination already exists: {}",
            destination.display()
        )));
    }
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).map_err(|e| ApiError::bad_request(e.to_string()))?;
    }
    std::fs::rename(&source, &destination).map_err(|e| ApiError::bad_request(e.to_string()))?;
    let destination_str = destination.to_string_lossy().to_string();
    sqlx::query("UPDATE media_items SET path = ?, target_path = NULL, updated_at = datetime('now') WHERE id = ?")
        .bind(&destination_str)
        .bind(&id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(json!({"ok": true, "id": id, "path": destination_str})))
}

#[derive(Deserialize)]
pub(crate) struct SearchAllQuery {
    q: Option<String>,
    #[serde(default)]
    limit: Option<i64>,
}

pub(crate) async fn search_all(
    State(s): State<AppState>,
    Query(params): Query<SearchAllQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let query = params.q.unwrap_or_default();
    let query = query.trim().to_string();
    if query.is_empty() {
        return Err(ApiError::bad_request("query parameter q is required"));
    }
    let limit = params.limit.unwrap_or(20).clamp(1, 100);
    let like = format!("%{query}%");
    let pool = db_pool(&s)?;
    let items = sqlx::query(
        "SELECT id, kind, COALESCE(NULLIF(display_title, ''), title) AS title, year, path FROM media_items WHERE COALESCE(NULLIF(display_title, ''), title) LIKE ? ORDER BY title COLLATE NOCASE LIMIT ?",
    )
    .bind(&like)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let requests = sqlx::query(
        "SELECT id, title, year, kind, status FROM requests WHERE title LIKE ? ORDER BY id DESC LIMIT ?",
    )
    .bind(&like)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let subtitles = sqlx::query(
        "SELECT id, path, language FROM subtitles WHERE path LIKE ? ORDER BY id DESC LIMIT ?",
    )
    .bind(&like)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(json!({
        "query": query,
        "items": items.iter().map(|r| json!({
            "id": r.get::<String,_>("id"),
            "kind": r.get::<String,_>("kind"),
            "title": r.get::<String,_>("title"),
            "year": r.try_get::<i64,_>("year").ok(),
            "path": r.get::<String,_>("path"),
        })).collect::<Vec<_>>(),
        "requests": requests.iter().map(|r| json!({
            "id": r.get::<i64,_>("id"),
            "title": r.get::<String,_>("title"),
            "year": r.try_get::<i64,_>("year").ok(),
            "kind": r.get::<String,_>("kind"),
            "status": r.get::<String,_>("status"),
        })).collect::<Vec<_>>(),
        "subtitles": subtitles.iter().map(|r| json!({
            "id": r.get::<i64,_>("id"),
            "path": r.get::<String,_>("path"),
            "language": r.try_get::<String,_>("language").ok(),
        })).collect::<Vec<_>>(),
    })))
}

pub(crate) async fn list_genres(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT g.id, g.name, COUNT(i.item_id) AS n FROM genres g LEFT JOIN item_genres i ON i.genre_id = g.id GROUP BY g.id ORDER BY g.name",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| json!({"id": r.get::<i64,_>("id"), "name": r.get::<String,_>("name"), "count": r.get::<i64,_>("n")}))
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn list_persons(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT p.id, p.name, COUNT(i.item_id) AS n FROM persons p LEFT JOIN item_persons i ON i.person_id = p.id GROUP BY p.id ORDER BY p.name",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| json!({"id": r.get::<i64,_>("id"), "name": r.get::<String,_>("name"), "count": r.get::<i64,_>("n")}))
        .collect();
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct GenresReq {
    genres: Vec<String>,
}

pub(crate) async fn add_item_genres(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<GenresReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    for genre in &req.genres {
        let genre = genre.trim();
        if genre.is_empty() {
            continue;
        }
        sqlx::query("INSERT OR IGNORE INTO genres (name) VALUES (?)")
            .bind(genre)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        let genre_id: i64 = sqlx::query_scalar("SELECT id FROM genres WHERE name = ?")
            .bind(genre)
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        sqlx::query("INSERT OR IGNORE INTO item_genres (item_id, genre_id) VALUES (?, ?)")
            .bind(&id)
            .bind(genre_id)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    }
    Ok(Json(json!({"ok": true, "item_id": id})))
}

pub(crate) async fn item_genres_list(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT g.id, g.name FROM genres g JOIN item_genres i ON i.genre_id = g.id WHERE i.item_id = ? ORDER BY g.name",
    )
    .bind(&id)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| json!({"id": r.get::<i64,_>("id"), "name": r.get::<String,_>("name")}))
        .collect();
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct PersonsReq {
    persons: Vec<PersonReq>,
}

#[derive(Deserialize)]
pub(crate) struct PersonReq {
    name: String,
    #[serde(default)]
    role: Option<String>,
}

pub(crate) async fn add_item_persons(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PersonsReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    for person in &req.persons {
        let name = person.name.trim();
        if name.is_empty() {
            continue;
        }
        sqlx::query("INSERT OR IGNORE INTO persons (name) VALUES (?)")
            .bind(name)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        let person_id: i64 = sqlx::query_scalar("SELECT id FROM persons WHERE name = ?")
            .bind(name)
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        sqlx::query(
            "INSERT OR IGNORE INTO item_persons (item_id, person_id, role) VALUES (?, ?, ?)",
        )
        .bind(&id)
        .bind(person_id)
        .bind(person.role.as_deref().unwrap_or("actor"))
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    }
    Ok(Json(json!({"ok": true, "item_id": id})))
}

pub(crate) async fn read_nfo(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<axum::response::Response, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    let row = sqlx::query("SELECT path, kind FROM media_items WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    let path: String = row.get("path");
    let kind: String = row.get("kind");
    let name = if kind.eq_ignore_ascii_case("series") {
        "tvshow.nfo"
    } else {
        "movie.nfo"
    };
    let nfo = std::path::Path::new(&path)
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join(name);
    match std::fs::read_to_string(&nfo) {
        Ok(content) => Ok((
            [(axum::http::header::CONTENT_TYPE, "application/xml")],
            content,
        )
            .into_response()),
        Err(_) => Err(ApiError::not_found(format!(
            "nfo not found: {}",
            nfo.display()
        ))),
    }
}

pub(crate) async fn write_nfo(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
    let row = sqlx::query("SELECT title, year, path, kind FROM media_items WHERE id = ?")
        .bind(&id)
        .fetch_optional(db)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    let title: String = row.get("title");
    let year: Option<i64> = row.try_get("year").ok();
    let path: String = row.get("path");
    let kind: String = row.get("kind");
    let p = std::path::Path::new(&path);
    let dir = p.parent().unwrap_or_else(|| std::path::Path::new("."));
    let nfo_name = if kind.eq_ignore_ascii_case("series") {
        "tvshow.nfo"
    } else {
        "movie.nfo"
    };
    let nfo_path = dir.join(nfo_name);
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<{}>\n  <title>{}</title>\n  <year>{}</year>\n</{}>\n",
        if kind.eq_ignore_ascii_case("series") {
            "tvshow"
        } else {
            "movie"
        },
        xml_escape(&title),
        year.map(|y| y.to_string()).unwrap_or_default(),
        if kind.eq_ignore_ascii_case("series") {
            "tvshow"
        } else {
            "movie"
        },
    );
    std::fs::write(&nfo_path, xml).map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({"ok": true, "path": nfo_path})))
}

pub(crate) fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(feature = "media")]
pub(crate) async fn load_naming_templates(pool: &SqlitePool) {
    let mut templates = crate::naming::Templates::default();
    if let Ok(rows) = sqlx::query("SELECT kind, folder, file FROM naming_templates")
        .fetch_all(pool)
        .await
    {
        for row in rows {
            let kind: String = row.get("kind");
            let folder: Option<String> = row.try_get("folder").ok().flatten();
            let file: Option<String> = row.try_get("file").ok().flatten();
            match kind.as_str() {
                "movie_folder" => {
                    if let Some(value) = folder {
                        templates.movie_folder = value;
                    }
                }
                "movie_file" => {
                    if let Some(value) = file {
                        templates.movie_file = value;
                    }
                }
                "series_file" => {
                    if let Some(value) = file {
                        templates.series_file = value;
                    }
                }
                "anime_file" => {
                    if let Some(value) = file {
                        templates.anime_file = value;
                    }
                }
                _ => {}
            }
        }
    }
    crate::naming::set_templates(templates);
}

#[cfg(feature = "media")]
pub(crate) async fn get_naming_templates(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    load_naming_templates(pool).await;
    let templates = crate::naming::templates();
    Ok(Json(json!({
        "movie_folder": templates.movie_folder,
        "movie_file": templates.movie_file,
        "series_file": templates.series_file,
        "anime_file": templates.anime_file,
    })))
}

#[cfg(feature = "media")]
#[derive(Deserialize)]
pub(crate) struct NamingTemplatesReq {
    #[serde(default)]
    movie_folder: Option<String>,
    #[serde(default)]
    movie_file: Option<String>,
    #[serde(default)]
    series_file: Option<String>,
    #[serde(default)]
    anime_file: Option<String>,
}

#[cfg(feature = "media")]
pub(crate) async fn set_naming_templates(
    State(s): State<AppState>,
    Json(req): Json<NamingTemplatesReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let entries = [
        ("movie_folder", None::<String>, req.movie_folder),
        ("movie_file", None::<String>, req.movie_file),
        ("series_file", None::<String>, req.series_file),
        ("anime_file", None::<String>, req.anime_file),
    ];
    for (kind, folder, file) in entries {
        if folder.is_none() && file.is_none() {
            continue;
        }
        sqlx::query(
            "INSERT INTO naming_templates (kind, folder, file) VALUES (?, ?, ?)
             ON CONFLICT(kind) DO UPDATE SET folder=COALESCE(excluded.folder, naming_templates.folder), file=COALESCE(excluded.file, naming_templates.file)",
        )
        .bind(kind)
        .bind(folder)
        .bind(file)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    }
    load_naming_templates(pool).await;
    Ok(Json(json!({"ok": true})))
}

#[cfg(feature = "media")]
pub(crate) async fn get_watch_state(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row = sqlx::query("SELECT interval_seconds, last_run FROM watch_state WHERE id = 1")
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found("watch state missing"))?;
    Ok(Json(json!({
        "interval_seconds": row.get::<i64,_>("interval_seconds"),
        "last_run": row.try_get::<String,_>("last_run").ok(),
    })))
}

#[cfg(feature = "media")]
#[derive(Deserialize)]
pub(crate) struct WatchReq {
    interval_seconds: i64,
}

#[cfg(feature = "media")]
pub(crate) async fn set_watch_state(
    State(s): State<AppState>,
    Json(req): Json<WatchReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if req.interval_seconds < 0 {
        return Err(ApiError::bad_request(
            "interval_seconds must be zero or positive",
        ));
    }
    let pool = db_pool(&s)?;
    sqlx::query("UPDATE watch_state SET interval_seconds = ? WHERE id = 1")
        .bind(req.interval_seconds)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(
        json!({"ok": true, "interval_seconds": req.interval_seconds}),
    ))
}

#[cfg(feature = "media")]
pub(crate) async fn item_intro(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let path: Option<String> = sqlx::query_scalar("SELECT path FROM media_items WHERE id = ?")
        .bind(&id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let path = path.ok_or_else(|| ApiError::not_found(format!("item not found: {id}")))?;
    let chapters = crate::media::ffprobe::chapters(&path);
    match crate::media::ffprobe::intro_range(&chapters) {
        Some((start, end)) => Ok(Json(json!({
            "id": id,
            "start_seconds": start,
            "end_seconds": end,
        }))),
        None => Ok(Json(
            json!({"id": id, "start_seconds": null, "end_seconds": null}),
        )),
    }
}
