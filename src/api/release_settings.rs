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
        let min_size: Option<i64> = row.try_get("min_size").ok();
        let max_size: Option<i64> = row.try_get("max_size").ok();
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
