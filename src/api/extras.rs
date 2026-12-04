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
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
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
    Json(req): Json<PlaybackReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let Some(db) = &s.db else {
        return Err(ApiError::not_found("no database"));
    };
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
    let rows = sqlx::query("SELECT id, name, kind, interval_seconds, enabled, last_run, created_at FROM scheduled_tasks ORDER BY id")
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
        metadata.episodes = vec![req.episode.unwrap_or(1)];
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
    Ok(Json(json!({
        "source": report.source,
        "destination": report.destination,
        "status": report.status.as_str(),
        "reason": report.reason,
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
