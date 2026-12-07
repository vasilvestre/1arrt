//! Delay profiles and release restrictions.

use super::*;

#[derive(Deserialize)]
pub(crate) struct DelayReq {
    name: String,
    #[serde(default = "default_minutes")]
    minutes: i64,
    #[serde(default = "default_protocol")]
    protocol: String,
}

pub(crate) fn default_minutes() -> i64 {
    30
}
pub(crate) fn default_protocol() -> String {
    "torrent".to_string()
}

pub(crate) async fn list_delay_profiles(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, name, minutes, protocol, enabled FROM delay_profiles ORDER BY name",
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
                "minutes": r.get::<i64,_>("minutes"),
                "protocol": r.get::<String,_>("protocol"),
                "enabled": r.get::<i64,_>("enabled") != 0,
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn add_delay_profile(
    State(s): State<AppState>,
    Json(req): Json<DelayReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() || req.minutes < 0 {
        return Err(ApiError::bad_request(
            "name and non-negative minutes are required",
        ));
    }
    let pool = db_pool(&s)?;
    let result =
        sqlx::query("INSERT INTO delay_profiles (name, minutes, protocol) VALUES (?, ?, ?)")
            .bind(req.name.trim())
            .bind(req.minutes)
            .bind(&req.protocol)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_delay_profile(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM delay_profiles WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

#[derive(Deserialize)]
pub(crate) struct RestrictionReq {
    name: String,
    #[serde(default)]
    required: Vec<String>,
    #[serde(default)]
    ignored: Vec<String>,
    #[serde(default)]
    min_size: Option<i64>,
    #[serde(default)]
    max_size: Option<i64>,
}

pub(crate) async fn list_restrictions(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, name, required, ignored, min_size, max_size, enabled FROM restrictions ORDER BY name",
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
                "required": r.get::<String,_>("required"),
                "ignored": r.get::<String,_>("ignored"),
                "min_size": r.try_get::<i64,_>("min_size").ok(),
                "max_size": r.try_get::<i64,_>("max_size").ok(),
                "enabled": r.get::<i64,_>("enabled") != 0,
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn add_restriction(
    State(s): State<AppState>,
    Json(req): Json<RestrictionReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let pool = db_pool(&s)?;
    let required = serde_json::to_string(&req.required).unwrap_or_else(|_| "[]".to_string());
    let ignored = serde_json::to_string(&req.ignored).unwrap_or_else(|_| "[]".to_string());
    let result = sqlx::query(
        "INSERT INTO restrictions (name, required, ignored, min_size, max_size) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(req.name.trim())
    .bind(&required)
    .bind(&ignored)
    .bind(req.min_size)
    .bind(req.max_size)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_restriction(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM restrictions WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

/// Filter releases against every enabled restriction.
pub(crate) async fn apply_restrictions(state: &AppState, releases: Vec<Release>) -> Vec<Release> {
    let Some(pool) = &state.db else {
        return releases;
    };
    let rows = match sqlx::query(
        "SELECT required, ignored, min_size, max_size FROM restrictions WHERE enabled = 1",
    )
    .fetch_all(pool)
    .await
    {
        Ok(rows) => rows,
        Err(_) => return releases,
    };
    let mut out = releases;
    for row in rows {
        let required: Vec<String> =
            serde_json::from_str(&row.try_get::<String, _>("required").unwrap_or_default())
                .unwrap_or_default();
        let ignored: Vec<String> =
            serde_json::from_str(&row.try_get::<String, _>("ignored").unwrap_or_default())
                .unwrap_or_default();
        let min_size: Option<i64> = row.try_get::<Option<i64>, _>("min_size").ok().flatten();
        let max_size: Option<i64> = row.try_get::<Option<i64>, _>("max_size").ok().flatten();
        out.retain(|release| {
            let title = release.title.to_ascii_lowercase();
            let has_required = required
                .iter()
                .all(|term| title.contains(&term.to_ascii_lowercase()));
            let has_ignored = ignored
                .iter()
                .any(|term| title.contains(&term.to_ascii_lowercase()));
            let size = release.size as i64;
            let size_ok =
                min_size.is_none_or(|min| size >= min) && max_size.is_none_or(|max| size <= max);
            has_required && !has_ignored && size_ok
        });
    }
    out
}

#[derive(Deserialize)]
pub(crate) struct TrashProfile {
    name: String,
    body: String,
}

#[derive(Deserialize)]
pub(crate) struct TrashFormat {
    name: String,
    #[serde(default)]
    score: i32,
    #[serde(default)]
    forbidden: bool,
}

#[derive(Deserialize, Default)]
pub(crate) struct TrashConfig {
    #[serde(default)]
    profiles: Vec<TrashProfile>,
    #[serde(default)]
    custom_formats: Vec<TrashFormat>,
}

pub(crate) async fn trash_preview(
    State(s): State<AppState>,
    Json(config): Json<TrashConfig>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let mut profile_create = 0;
    let mut profile_update = 0;
    let mut profile_unchanged = 0;
    for profile in &config.profiles {
        let existing: Option<String> =
            sqlx::query_scalar("SELECT body FROM profiles WHERE name = ?")
                .bind(&profile.name)
                .fetch_optional(pool)
                .await
                .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        match existing {
            None => profile_create += 1,
            Some(body) if body.trim() == profile.body.trim() => profile_unchanged += 1,
            Some(_) => profile_update += 1,
        }
    }
    let mut format_create = 0;
    let mut format_update = 0;
    let mut format_unchanged = 0;
    for format in &config.custom_formats {
        let existing: Option<(i64, i64)> =
            sqlx::query_as("SELECT score, forbidden FROM custom_formats WHERE name = ?")
                .bind(&format.name)
                .fetch_optional(pool)
                .await
                .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        match existing {
            None => format_create += 1,
            Some((score, forbidden))
                if score == format.score as i64 && (forbidden != 0) == format.forbidden =>
            {
                format_unchanged += 1
            }
            Some(_) => format_update += 1,
        }
    }
    Ok(Json(json!({
        "dry_run": true,
        "profiles": {
            "create": profile_create,
            "update": profile_update,
            "unchanged": profile_unchanged,
        },
        "custom_formats": {
            "create": format_create,
            "update": format_update,
            "unchanged": format_unchanged,
        },
    })))
}

pub(crate) async fn apply_trash_config(
    pool: &SqlitePool,
    config: &TrashConfig,
) -> Result<(i64, i64), ApiError> {
    let mut profiles = 0;
    for profile in &config.profiles {
        if profile.name.trim().is_empty() {
            return Err(ApiError::bad_request("profile name is required"));
        }
        crate::quality::QualityProfile::from_toml_str(&profile.body)
            .map_err(|e| ApiError::bad_request(format!("invalid profile {}: {e}", profile.name)))?;
        sqlx::query(
            "INSERT INTO profiles (name, body, updated_at) VALUES (?, ?, datetime('now'))
             ON CONFLICT(name) DO UPDATE SET body=excluded.body, updated_at=datetime('now')",
        )
        .bind(profile.name.trim())
        .bind(&profile.body)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        profiles += 1;
    }
    let mut formats = 0;
    for format in &config.custom_formats {
        if format.name.trim().is_empty() {
            return Err(ApiError::bad_request("custom format name is required"));
        }
        sqlx::query(
            "INSERT INTO custom_formats (name, score, forbidden, updated_at) VALUES (?, ?, ?, datetime('now'))
             ON CONFLICT(name) DO UPDATE SET score=excluded.score, forbidden=excluded.forbidden, updated_at=datetime('now')",
        )
        .bind(format.name.trim())
        .bind(format.score)
        .bind(if format.forbidden { 1i64 } else { 0i64 })
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        formats += 1;
    }
    Ok((profiles, formats))
}

pub(crate) async fn trash_apply(
    State(s): State<AppState>,
    Json(config): Json<TrashConfig>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let (profiles, formats) = apply_trash_config(pool, &config).await?;
    Ok(Json(json!({
        "dry_run": false,
        "profiles": profiles,
        "custom_formats": formats,
    })))
}

pub(crate) async fn list_custom_formats(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT name, score, forbidden FROM custom_formats ORDER BY name")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "name": r.get::<String,_>("name"),
                "score": r.get::<i64,_>("score"),
                "forbidden": r.get::<i64,_>("forbidden") != 0,
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct ReleaseFilterReq {
    name: String,
    #[serde(default)]
    required: Vec<String>,
    #[serde(default)]
    ignored: Vec<String>,
    #[serde(default)]
    min_size: Option<i64>,
    #[serde(default)]
    max_size: Option<i64>,
    #[serde(default = "default_filter_action")]
    action: String,
}

pub(crate) fn default_filter_action() -> String {
    "grab".to_string()
}

pub(crate) async fn list_filters(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, name, required, ignored, min_size, max_size, action, enabled FROM release_filters ORDER BY name",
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
                "required": r.get::<String,_>("required"),
                "ignored": r.get::<String,_>("ignored"),
                "min_size": r.try_get::<i64,_>("min_size").ok(),
                "max_size": r.try_get::<i64,_>("max_size").ok(),
                "action": r.get::<String,_>("action"),
                "enabled": r.get::<i64,_>("enabled") != 0,
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn add_filter(
    State(s): State<AppState>,
    Json(req): Json<ReleaseFilterReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let pool = db_pool(&s)?;
    let required = serde_json::to_string(&req.required).unwrap_or_else(|_| "[]".to_string());
    let ignored = serde_json::to_string(&req.ignored).unwrap_or_else(|_| "[]".to_string());
    let result = sqlx::query(
        "INSERT INTO release_filters (name, required, ignored, min_size, max_size, action) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(req.name.trim())
    .bind(&required)
    .bind(&ignored)
    .bind(req.min_size)
    .bind(req.max_size)
    .bind(&req.action)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_filter(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM release_filters WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

#[derive(Deserialize)]
pub(crate) struct FilterTestReq {
    title: String,
    #[serde(default)]
    size: i64,
}

pub(crate) async fn filter_test(
    State(s): State<AppState>,
    Json(req): Json<FilterTestReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT name, required, ignored, min_size, max_size, action FROM release_filters WHERE enabled = 1",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let title = req.title.to_ascii_lowercase();
    let mut matched = Vec::new();
    let mut action = "none".to_string();
    for row in rows {
        let required: Vec<String> =
            serde_json::from_str(&row.try_get::<String, _>("required").unwrap_or_default())
                .unwrap_or_default();
        let ignored: Vec<String> =
            serde_json::from_str(&row.try_get::<String, _>("ignored").unwrap_or_default())
                .unwrap_or_default();
        let min_size: Option<i64> = row.try_get::<Option<i64>, _>("min_size").ok().flatten();
        let max_size: Option<i64> = row.try_get::<Option<i64>, _>("max_size").ok().flatten();
        let has_required = required
            .iter()
            .all(|term| title.contains(&term.to_ascii_lowercase()));
        let has_ignored = ignored
            .iter()
            .any(|term| title.contains(&term.to_ascii_lowercase()));
        let size_ok = min_size.is_none_or(|min| req.size >= min)
            && max_size.is_none_or(|max| req.size <= max);
        if has_required && !has_ignored && size_ok {
            if action == "none" {
                action = row.get::<String, _>("action");
            }
            matched.push(row.get::<String, _>("name"));
        }
    }
    Ok(Json(json!({
        "title": req.title,
        "matched": matched,
        "action": action,
        "accepted": action != "none" || !matched.is_empty(),
    })))
}

pub(crate) async fn fetch_and_apply(pool: &SqlitePool, url: &str) -> Result<(i64, i64), ApiError> {
    let resp = reqwest::get(url)
        .await
        .map_err(|e| ApiError::from(Error::Other(format!("fetch failed: {e}"))))?;
    let body = resp
        .text()
        .await
        .map_err(|e| ApiError::from(Error::Other(format!("read failed: {e}"))))?;
    let config: TrashConfig = serde_json::from_str(&body)
        .map_err(|e| ApiError::bad_request(format!("invalid trash config: {e}")))?;
    apply_trash_config(pool, &config).await
}

#[derive(Deserialize)]
pub(crate) struct TrashSourceReq {
    name: String,
    url: String,
    #[serde(default = "default_source_interval")]
    interval_minutes: i64,
}

pub(crate) fn default_source_interval() -> i64 {
    1440
}

pub(crate) async fn list_trash_sources(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, name, url, interval_minutes, enabled, last_run FROM trash_sources ORDER BY name",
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
                "url": r.get::<String,_>("url"),
                "interval_minutes": r.get::<i64,_>("interval_minutes"),
                "enabled": r.get::<i64,_>("enabled") != 0,
                "last_run": r.try_get::<String,_>("last_run").ok(),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn add_trash_source(
    State(s): State<AppState>,
    Json(req): Json<TrashSourceReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() || req.url.trim().is_empty() {
        return Err(ApiError::bad_request("name and url are required"));
    }
    let pool = db_pool(&s)?;
    let result =
        sqlx::query("INSERT INTO trash_sources (name, url, interval_minutes) VALUES (?, ?, ?)")
            .bind(req.name.trim())
            .bind(req.url.trim())
            .bind(req.interval_minutes)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_trash_source(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM trash_sources WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

pub(crate) async fn sync_trash_source(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let url: Option<String> = sqlx::query_scalar("SELECT url FROM trash_sources WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let url = url.ok_or_else(|| ApiError::not_found(format!("trash source not found: {id}")))?;
    let (profiles, formats) = fetch_and_apply(pool, &url).await?;
    sqlx::query("UPDATE trash_sources SET last_run = datetime('now') WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(json!({
        "ok": true,
        "profiles": profiles,
        "custom_formats": formats,
    })))
}

/// Apply every enabled source whose interval has elapsed.
pub async fn run_due_trash_sources(pool: &SqlitePool) {
    let rows = match sqlx::query(
        "SELECT id, url, interval_minutes, last_run FROM trash_sources WHERE enabled = 1",
    )
    .fetch_all(pool)
    .await
    {
        Ok(rows) => rows,
        Err(_) => return,
    };
    for row in rows {
        let id: i64 = row.get("id");
        let url: String = row.get("url");
        let interval: i64 = row.get("interval_minutes");
        let last_run: Option<String> = row.try_get("last_run").ok();
        let due = match last_run {
            Some(lr) => chrono::DateTime::parse_from_rfc3339(&lr)
                .map(|dt| {
                    (chrono::Utc::now() - dt.with_timezone(&chrono::Utc)).num_minutes() >= interval
                })
                .unwrap_or(true),
            None => true,
        };
        if !due {
            continue;
        }
        if fetch_and_apply(pool, &url).await.is_ok() {
            let _ = sqlx::query("UPDATE trash_sources SET last_run = datetime('now') WHERE id = ?")
                .bind(id)
                .execute(pool)
                .await;
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct AutomationReq {
    name: String,
    filter_id: i64,
    #[serde(default)]
    download_client: Option<String>,
}

pub(crate) async fn list_automations(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, name, filter_id, download_client, enabled FROM automations ORDER BY name",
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
                "filter_id": r.get::<i64,_>("filter_id"),
                "download_client": r.try_get::<String,_>("download_client").ok(),
                "enabled": r.get::<i64,_>("enabled") != 0,
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn add_automation(
    State(s): State<AppState>,
    Json(req): Json<AutomationReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let pool = db_pool(&s)?;
    let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM release_filters WHERE id = ?")
        .bind(req.filter_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if exists.is_none() {
        return Err(ApiError::bad_request("filter_id does not exist"));
    }
    let result =
        sqlx::query("INSERT INTO automations (name, filter_id, download_client) VALUES (?, ?, ?)")
            .bind(req.name.trim())
            .bind(req.filter_id)
            .bind(&req.download_client)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_automation(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM automations WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

#[derive(Deserialize)]
pub(crate) struct AutomationRunReq {
    title: String,
    #[serde(default)]
    size: i64,
    #[serde(default)]
    url: Option<String>,
}

pub(crate) async fn run_automation(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<AutomationRunReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row = sqlx::query(
        "SELECT a.download_client, f.required, f.ignored, f.min_size, f.max_size
         FROM automations a JOIN release_filters f ON f.id = a.filter_id
         WHERE a.id = ? AND a.enabled = 1 AND f.enabled = 1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
    .ok_or_else(|| ApiError::not_found(format!("automation not found: {id}")))?;
    let required: Vec<String> =
        serde_json::from_str(&row.try_get::<String, _>("required").unwrap_or_default())
            .unwrap_or_default();
    let ignored: Vec<String> =
        serde_json::from_str(&row.try_get::<String, _>("ignored").unwrap_or_default())
            .unwrap_or_default();
    let min_size: Option<i64> = row.try_get::<Option<i64>, _>("min_size").ok().flatten();
    let max_size: Option<i64> = row.try_get::<Option<i64>, _>("max_size").ok().flatten();
    let title = req.title.to_ascii_lowercase();
    let matched = required
        .iter()
        .all(|term| title.contains(&term.to_ascii_lowercase()))
        && !ignored
            .iter()
            .any(|term| title.contains(&term.to_ascii_lowercase()))
        && min_size.is_none_or(|min| req.size >= min)
        && max_size.is_none_or(|max| req.size <= max);

    let mut grabbed = false;
    if matched && let Some(url) = req.url.as_deref().filter(|u| !u.is_empty()) {
        let selected = row.try_get::<String, _>("download_client").ok();
        let client = if let Some(name) = &selected {
            s.download_client_cfgs
                .lock()
                .unwrap()
                .iter()
                .find(|cfg| cfg.name.eq_ignore_ascii_case(name))
                .cloned()
                .map(|cfg| {
                    crate::download::QBittorrentClient::with_paths(
                        cfg.url,
                        cfg.username.unwrap_or_default(),
                        cfg.password.unwrap_or_default(),
                        cfg.save_path,
                        cfg.category,
                        cfg.tags,
                    )
                })
        } else {
            None
        };
        let client = match client {
            Some(client) => Some(std::sync::Arc::new(client)),
            None => s.download_client.lock().unwrap().clone(),
        };
        let grab = crate::download::pipeline::Release {
            url,
            title: &req.title,
            request_id: None,
            item_id: None,
        };
        if let Some(client) = client
            && super::grab_release(&s, client.as_ref(), grab).await.is_ok()
        {
            grabbed = true;
        }
    }
    Ok(Json(json!({
        "matched": matched,
        "grabbed": grabbed,
    })))
}

#[derive(Deserialize)]
pub(crate) struct IrcNetworkReq {
    name: String,
    host: String,
    #[serde(default = "default_irc_port")]
    port: i64,
    nick: String,
    #[serde(default)]
    channels: Vec<String>,
}

pub(crate) fn default_irc_port() -> i64 {
    6697
}

pub(crate) async fn list_irc_networks(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, name, host, port, nick, channels, enabled FROM irc_networks ORDER BY name",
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
                "host": r.get::<String,_>("host"),
                "port": r.get::<i64,_>("port"),
                "nick": r.get::<String,_>("nick"),
                "channels": r.get::<String,_>("channels"),
                "enabled": r.get::<i64,_>("enabled") != 0,
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn add_irc_network(
    State(s): State<AppState>,
    Json(req): Json<IrcNetworkReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() || req.host.trim().is_empty() || req.nick.trim().is_empty() {
        return Err(ApiError::bad_request("name, host and nick are required"));
    }
    let channels = serde_json::to_string(&req.channels).unwrap_or_else(|_| "[]".to_string());
    let pool = db_pool(&s)?;
    let result = sqlx::query(
        "INSERT INTO irc_networks (name, host, port, nick, channels) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(req.name.trim())
    .bind(req.host.trim())
    .bind(req.port)
    .bind(req.nick.trim())
    .bind(&channels)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_irc_network(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM irc_networks WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

#[derive(Deserialize)]
pub(crate) struct AnnounceReq {
    #[serde(default)]
    network: Option<String>,
    #[serde(default)]
    channel: Option<String>,
    title: String,
    #[serde(default)]
    size: i64,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    info_hash: Option<String>,
}

pub(crate) async fn ingest_announce(
    State(s): State<AppState>,
    Json(req): Json<AnnounceReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.title.trim().is_empty() {
        return Err(ApiError::bad_request("title is required"));
    }
    let pool = db_pool(&s)?;
    let filters = sqlx::query(
        "SELECT name, required, ignored, min_size, max_size FROM release_filters WHERE enabled = 1",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let title = req.title.to_ascii_lowercase();
    let mut matched_filter: Option<String> = None;
    for row in filters {
        let required: Vec<String> =
            serde_json::from_str(&row.try_get::<String, _>("required").unwrap_or_default())
                .unwrap_or_default();
        let ignored: Vec<String> =
            serde_json::from_str(&row.try_get::<String, _>("ignored").unwrap_or_default())
                .unwrap_or_default();
        let min_size: Option<i64> = row.try_get::<Option<i64>, _>("min_size").ok().flatten();
        let max_size: Option<i64> = row.try_get::<Option<i64>, _>("max_size").ok().flatten();
        let ok = required
            .iter()
            .all(|term| title.contains(&term.to_ascii_lowercase()))
            && !ignored
                .iter()
                .any(|term| title.contains(&term.to_ascii_lowercase()))
            && min_size.is_none_or(|min| req.size >= min)
            && max_size.is_none_or(|max| req.size <= max);
        if ok {
            matched_filter = Some(row.get::<String, _>("name"));
            break;
        }
    }
    let mut status = if matched_filter.is_some() {
        "matched"
    } else {
        "ignored"
    };
    if matched_filter.is_some()
        && let Some(url) = req.url.as_deref().filter(|u| !u.is_empty())
    {
        let client = s.download_client.lock().unwrap().clone();
        let grab = crate::download::pipeline::Release {
            url,
            title: &req.title,
            request_id: None,
            item_id: None,
        };
        if let Some(client) = client
            && super::grab_release(&s, client.as_ref(), grab).await.is_ok()
        {
            status = "grabbed";
        }
    }
    let result = sqlx::query(
        "INSERT INTO irc_announces (network, channel, title, size, url, info_hash, matched_filter, status) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&req.network)
    .bind(&req.channel)
    .bind(req.title.trim())
    .bind(req.size)
    .bind(&req.url)
    .bind(&req.info_hash)
    .bind(&matched_filter)
    .bind(status)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": result.last_insert_rowid(),
            "matched_filter": matched_filter,
            "status": status,
        })),
    ))
}

pub(crate) async fn list_announces(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, network, channel, title, size, matched_filter, status, created_at FROM irc_announces ORDER BY id DESC LIMIT 200",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "network": r.try_get::<String,_>("network").ok(),
                "channel": r.try_get::<String,_>("channel").ok(),
                "title": r.get::<String,_>("title"),
                "size": r.get::<i64,_>("size"),
                "matched_filter": r.try_get::<String,_>("matched_filter").ok(),
                "status": r.get::<String,_>("status"),
                "created_at": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct ExplainReq {
    #[serde(default = "default_explain_profile")]
    profile: String,
    title: String,
    #[serde(default)]
    size: u64,
}

pub(crate) fn default_explain_profile() -> String {
    "hd-1080p".to_string()
}

pub(crate) async fn explain_score(
    State(_s): State<AppState>,
    Json(req): Json<ExplainReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let profile = crate::quality::builtin_profile(&req.profile)
        .map_err(|_| ApiError::bad_request(format!("unknown profile: {}", req.profile)))?;
    let release = Release {
        title: req.title.clone(),
        download_url: String::new(),
        size: req.size,
        indexer: "explain".to_string(),
        quality_hint: None,
        magnet: None,
    };
    let score = crate::quality::score(&profile, &release);
    Ok(Json(json!({
        "profile": profile.name,
        "title": req.title,
        "total": score.total,
        "matched_formats": score.matched_formats,
        "rejected": score.rejected,
        "reason": score.reason,
    })))
}

/// Apply release profiles: required/ignored filters plus preferred-word ordering.
pub(crate) async fn apply_release_profiles(
    state: &AppState,
    releases: Vec<Release>,
) -> Vec<Release> {
    let Some(pool) = &state.db else {
        return releases;
    };
    let rows =
        match sqlx::query("SELECT required, ignored, preferred FROM release_profiles WHERE 1 = 1")
            .fetch_all(pool)
            .await
        {
            Ok(rows) => rows,
            Err(_) => return releases,
        };
    if rows.is_empty() {
        return releases;
    }
    let mut filtered = releases;
    for row in rows {
        let required: Vec<String> =
            serde_json::from_str(&row.try_get::<String, _>("required").unwrap_or_default())
                .unwrap_or_default();
        let ignored: Vec<String> =
            serde_json::from_str(&row.try_get::<String, _>("ignored").unwrap_or_default())
                .unwrap_or_default();
        filtered.retain(|release| {
            let title = release.title.to_ascii_lowercase();
            let has_required = required
                .iter()
                .all(|term| title.contains(&term.to_ascii_lowercase()));
            let has_ignored = ignored
                .iter()
                .any(|term| title.contains(&term.to_ascii_lowercase()));
            has_required && !has_ignored
        });
    }
    // Re-load preferred terms once for ordering.
    let mut preferred_terms = Vec::new();
    if let Ok(rows) = sqlx::query("SELECT preferred FROM release_profiles")
        .fetch_all(pool)
        .await
    {
        for row in rows {
            let terms: Vec<String> =
                serde_json::from_str(&row.try_get::<String, _>("preferred").unwrap_or_default())
                    .unwrap_or_default();
            preferred_terms.extend(terms);
        }
    }
    if preferred_terms.is_empty() {
        return filtered;
    }
    filtered.sort_by_key(|release| {
        let title = release.title.to_ascii_lowercase();
        std::cmp::Reverse(
            preferred_terms
                .iter()
                .filter(|term| title.contains(&term.to_ascii_lowercase()))
                .count(),
        )
    });
    filtered
}

pub(crate) async fn rss_sync_status(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row = sqlx::query(
        "SELECT interval_minutes, last_run, last_count, last_error FROM rss_sync_state WHERE id = 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
    .ok_or_else(|| ApiError::not_found("rss sync state missing"))?;
    Ok(Json(json!({
        "interval_minutes": row.get::<i64,_>("interval_minutes"),
        "last_run": row.try_get::<String,_>("last_run").ok(),
        "last_count": row.get::<i64,_>("last_count"),
        "last_error": row.try_get::<String,_>("last_error").ok(),
    })))
}

#[derive(Deserialize)]
pub(crate) struct RssConfigReq {
    interval_minutes: i64,
}

pub(crate) async fn set_rss_sync(
    State(s): State<AppState>,
    Json(req): Json<RssConfigReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if req.interval_minutes < 1 {
        return Err(ApiError::bad_request("interval_minutes must be at least 1"));
    }
    let pool = db_pool(&s)?;
    sqlx::query("UPDATE rss_sync_state SET interval_minutes = ? WHERE id = 1")
        .bind(req.interval_minutes)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(
        json!({"ok": true, "interval_minutes": req.interval_minutes}),
    ))
}

pub(crate) async fn run_rss_sync(pool: &SqlitePool) -> (i64, Option<String>) {
    use crate::indexers::rss::{RssQuery, SearchKind, fetch};

    let indexers = crate::api::load_indexers(pool).await.unwrap_or_default();
    let client = reqwest::Client::new();
    let mut count = 0i64;
    let mut error = None;
    for cfg in indexers {
        let query = RssQuery {
            kind: Some(SearchKind::Search),
            query: None,
            categories: cfg.categories.clone(),
            api_key: cfg.api_key.clone(),
            limit: Some(50),
        };
        match fetch(&client, &cfg.url, &query).await {
            Ok(releases) => {
                for release in releases {
                    let _ = sqlx::query(
                        "INSERT INTO rss_releases (title, indexer, download_url, size, seen_at) VALUES (?, ?, ?, ?, datetime('now'))",
                    )
                    .bind(&release.title)
                    .bind(&release.indexer)
                    .bind(&release.download_url)
                    .bind(release.size as i64)
                    .execute(pool)
                    .await;
                    count += 1;
                }
            }
            Err(err) => error = Some(err.to_string()),
        }
    }
    let _ = sqlx::query(
        "UPDATE rss_sync_state SET last_run = datetime('now'), last_count = ?, last_error = ? WHERE id = 1",
    )
    .bind(count)
    .bind(&error)
    .execute(pool)
    .await;
    (count, error)
}

pub(crate) async fn trigger_rss_sync(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let (count, error) = run_rss_sync(pool).await;
    Ok(Json(json!({"ok": true, "count": count, "error": error})))
}

pub(crate) async fn list_rss_releases(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, title, indexer, download_url, size, seen_at FROM rss_releases ORDER BY id DESC LIMIT 200",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "title": r.get::<String,_>("title"),
                "indexer": r.try_get::<String,_>("indexer").ok(),
                "download_url": r.try_get::<String,_>("download_url").ok(),
                "size": r.get::<i64,_>("size"),
                "seen_at": r.get::<String,_>("seen_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

/// Run RSS sync when the configured interval has elapsed.
pub async fn run_due_rss_sync(pool: &SqlitePool) {
    let row =
        match sqlx::query("SELECT interval_minutes, last_run FROM rss_sync_state WHERE id = 1")
            .fetch_optional(pool)
            .await
        {
            Ok(Some(row)) => row,
            _ => return,
        };
    let interval: i64 = row.get("interval_minutes");
    let last_run: Option<String> = row.try_get("last_run").ok();
    let due = match last_run {
        Some(value) => chrono::DateTime::parse_from_rfc3339(&value)
            .map(|dt| {
                (chrono::Utc::now() - dt.with_timezone(&chrono::Utc)).num_minutes() >= interval
            })
            .unwrap_or(true),
        None => true,
    };
    if due {
        run_rss_sync(pool).await;
    }
}

#[derive(Deserialize)]
pub(crate) struct RssFeedReq {
    name: String,
    url: String,
}

pub(crate) async fn list_rss_feeds(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT id, name, url, enabled FROM rss_feeds ORDER BY name")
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
                "enabled": r.get::<i64,_>("enabled") != 0,
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn add_rss_feed(
    State(s): State<AppState>,
    Json(req): Json<RssFeedReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() || req.url.trim().is_empty() {
        return Err(ApiError::bad_request("name and url are required"));
    }
    let pool = db_pool(&s)?;
    let result = sqlx::query("INSERT INTO rss_feeds (name, url) VALUES (?, ?)")
        .bind(req.name.trim())
        .bind(req.url.trim())
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_rss_feed(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM rss_feeds WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

pub(crate) async fn sync_rss_feed(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row = sqlx::query("SELECT name, url FROM rss_feeds WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("rss feed not found: {id}")))?;
    let name: String = row.get("name");
    let url: String = row.get("url");
    let body = reqwest::get(&url)
        .await
        .map_err(|e| ApiError::from(Error::Other(format!("rss fetch failed: {e}"))))?
        .text()
        .await
        .map_err(|e| ApiError::from(Error::Other(format!("rss read failed: {e}"))))?;
    let releases = crate::indexers::rss::parse_rss_xml(&body, &name)
        .map_err(|e| ApiError::from(Error::Other(e.to_string())))?;
    let count = releases.len();
    for release in &releases {
        let _ = sqlx::query(
            "INSERT INTO rss_releases (title, indexer, download_url, size, seen_at) VALUES (?, ?, ?, ?, datetime('now'))",
        )
        .bind(&release.title)
        .bind(&release.indexer)
        .bind(&release.download_url)
        .bind(release.size as i64)
        .execute(pool)
        .await;
    }
    Ok(Json(json!({"ok": true, "count": count})))
}

#[derive(Deserialize)]
pub(crate) struct PushTargetReq {
    name: String,
    url: String,
    #[serde(default)]
    api_key: Option<String>,
}

pub(crate) async fn list_push_targets(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, name, url, api_key IS NOT NULL AS has_key FROM push_targets ORDER BY name",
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
                "url": r.get::<String,_>("url"),
                "has_api_key": r.get::<i64,_>("has_key") != 0,
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

pub(crate) async fn add_push_target(
    State(s): State<AppState>,
    Json(req): Json<PushTargetReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() || req.url.trim().is_empty() {
        return Err(ApiError::bad_request("name and url are required"));
    }
    let pool = db_pool(&s)?;
    let result = sqlx::query("INSERT INTO push_targets (name, url, api_key) VALUES (?, ?, ?)")
        .bind(req.name.trim())
        .bind(req.url.trim())
        .bind(&req.api_key)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "id": result.last_insert_rowid()})),
    ))
}

pub(crate) async fn delete_push_target(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM push_targets WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

#[derive(Deserialize)]
pub(crate) struct PushReleaseReq {
    target_id: i64,
    title: String,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    size: Option<i64>,
}

pub(crate) async fn push_release(
    State(s): State<AppState>,
    Json(req): Json<PushReleaseReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row = sqlx::query("SELECT name, url, api_key FROM push_targets WHERE id = ?")
        .bind(req.target_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .ok_or_else(|| ApiError::not_found(format!("push target not found: {}", req.target_id)))?;
    let name: String = row.get("name");
    let url: String = row.get("url");
    let api_key: Option<String> = row.try_get("api_key").ok().flatten();
    let client = reqwest::Client::new();
    let mut request = client.post(&url).json(&json!({
        "title": req.title,
        "downloadUrl": req.download_url,
        "size": req.size.unwrap_or(0),
        "protocol": "torrent",
    }));
    if let Some(key) = &api_key {
        request = request.header("X-Api-Key", key);
    }
    let resp = request
        .send()
        .await
        .map_err(|e| ApiError::from(Error::Other(format!("push failed: {e}"))))?;
    Ok(Json(json!({
        "ok": resp.status().is_success(),
        "target": name,
        "status": resp.status().as_u16(),
    })))
}
