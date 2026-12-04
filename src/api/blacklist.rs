//! Explicit release blacklist.

use super::*;

pub(crate) async fn list_blacklist(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT id, title, reason, created_at FROM blacklist ORDER BY id DESC")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "title": r.get::<String,_>("title"),
                "reason": r.try_get::<String,_>("reason").ok(),
                "created_at": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct BlacklistReq {
    title: String,
    #[serde(default)]
    reason: Option<String>,
}

pub(crate) async fn add_blacklist(
    State(s): State<AppState>,
    Json(req): Json<BlacklistReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let title = req.title.trim().to_string();
    if title.is_empty() {
        return Err(ApiError::bad_request("title is required"));
    }
    let pool = db_pool(&s)?;
    sqlx::query("INSERT INTO blacklist (title, reason) VALUES (?, ?) ON CONFLICT(title) DO UPDATE SET reason=excluded.reason")
        .bind(&title)
        .bind(&req.reason)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "title": title})),
    ))
}

pub(crate) async fn delete_blacklist(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM blacklist WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}

/// Remove releases whose title is blacklisted.
pub(crate) async fn apply_blacklist(state: &AppState, releases: Vec<Release>) -> Vec<Release> {
    let Some(pool) = &state.db else {
        return releases;
    };
    let rows = match sqlx::query("SELECT title FROM blacklist")
        .fetch_all(pool)
        .await
    {
        Ok(rows) => rows,
        Err(_) => return releases,
    };
    let blocked: Vec<String> = rows
        .iter()
        .map(|r| r.get::<String, _>("title").to_lowercase())
        .collect();
    releases
        .into_iter()
        .filter(|release| !blocked.contains(&release.title.to_lowercase()))
        .collect()
}
