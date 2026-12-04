//! Per-user library access and parental controls.

use super::*;

pub(crate) async fn list_user_libraries(
    State(s): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT library FROM user_libraries WHERE user_id = ? ORDER BY library")
        .bind(&user)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let libraries: Vec<String> = rows.iter().map(|r| r.get("library")).collect();
    Ok(Json(json!({"user": user, "libraries": libraries})))
}

#[derive(Deserialize)]
pub(crate) struct LibrariesReq {
    libraries: Vec<String>,
}

pub(crate) async fn set_user_libraries(
    State(s): State<AppState>,
    Path(user): Path<String>,
    Json(req): Json<LibrariesReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM user_libraries WHERE user_id = ?")
        .bind(&user)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    for library in &req.libraries {
        let library = library.trim();
        if library.is_empty() {
            continue;
        }
        sqlx::query("INSERT OR IGNORE INTO user_libraries (user_id, library) VALUES (?, ?)")
            .bind(&user)
            .bind(library)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    }
    Ok(Json(
        json!({"ok": true, "user": user, "libraries": req.libraries}),
    ))
}

pub(crate) async fn get_user_settings(
    State(s): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row = sqlx::query("SELECT max_rating FROM user_settings WHERE user_id = ?")
        .bind(&user)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let max_rating: Option<String> = row.and_then(|r| r.try_get("max_rating").ok());
    Ok(Json(json!({"user": user, "max_rating": max_rating})))
}

#[derive(Deserialize)]
pub(crate) struct UserSettingsReq {
    #[serde(default)]
    max_rating: Option<String>,
}

pub(crate) async fn set_user_settings(
    State(s): State<AppState>,
    Path(user): Path<String>,
    Json(req): Json<UserSettingsReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query(
        "INSERT INTO user_settings (user_id, max_rating, updated_at) VALUES (?, ?, datetime('now'))
         ON CONFLICT(user_id) DO UPDATE SET max_rating=excluded.max_rating, updated_at=datetime('now')",
    )
    .bind(&user)
    .bind(&req.max_rating)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(
        json!({"ok": true, "user": user, "max_rating": req.max_rating}),
    ))
}

#[derive(Deserialize)]
pub(crate) struct QuotaReq {
    limit_per_period: i64,
    period_days: i64,
}

/// Reject a request when the user is over their rolling quota.
pub(crate) async fn check_quota(pool: &SqlitePool, user: &str) -> Result<(), ApiError> {
    let row =
        sqlx::query("SELECT limit_per_period, period_days FROM request_quotas WHERE user_id = ?")
            .bind(user)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let Some(row) = row else {
        return Ok(());
    };
    let limit: i64 = row.get("limit_per_period");
    let days: i64 = row.get("period_days");
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM requests WHERE requested_by = ? AND created_at >= datetime('now', ?)",
    )
    .bind(user)
    .bind(format!("-{days} days"))
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if count >= limit {
        return Err(ApiError::too_many_requests(format!(
            "request quota reached for {user}: {count}/{limit} in {days} days"
        )));
    }
    Ok(())
}

pub(crate) async fn get_quota(
    State(s): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row =
        sqlx::query("SELECT limit_per_period, period_days FROM request_quotas WHERE user_id = ?")
            .bind(&user)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let (limit, days) = match row {
        Some(r) => (
            r.get::<i64, _>("limit_per_period"),
            r.get::<i64, _>("period_days"),
        ),
        None => (10, 7),
    };
    Ok(Json(
        json!({"user": user, "limit_per_period": limit, "period_days": days}),
    ))
}

pub(crate) async fn set_quota(
    State(s): State<AppState>,
    Path(user): Path<String>,
    Json(req): Json<QuotaReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if req.limit_per_period < 1 || req.period_days < 1 {
        return Err(ApiError::bad_request("limit and period must be positive"));
    }
    let pool = db_pool(&s)?;
    sqlx::query(
        "INSERT INTO request_quotas (user_id, limit_per_period, period_days, updated_at) VALUES (?, ?, ?, datetime('now'))
         ON CONFLICT(user_id) DO UPDATE SET limit_per_period=excluded.limit_per_period, period_days=excluded.period_days, updated_at=datetime('now')",
    )
    .bind(&user)
    .bind(req.limit_per_period)
    .bind(req.period_days)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(
        json!({"ok": true, "user": user, "limit_per_period": req.limit_per_period, "period_days": req.period_days}),
    ))
}

pub(crate) async fn list_watchlist(
    State(s): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows =
        sqlx::query("SELECT id, title, year, kind FROM watchlist WHERE user_id = ? ORDER BY title")
            .bind(&user)
            .fetch_all(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "title": r.get::<String,_>("title"),
                "year": r.try_get::<i64,_>("year").ok(),
                "kind": r.get::<String,_>("kind"),
            })
        })
        .collect();
    Ok(Json(json!({"user": user, "items": items})))
}

#[derive(Deserialize)]
pub(crate) struct WatchlistReq {
    title: String,
    #[serde(default)]
    year: Option<i64>,
    #[serde(default)]
    kind: Option<String>,
}

pub(crate) async fn add_watchlist(
    State(s): State<AppState>,
    Path(user): Path<String>,
    Json(req): Json<WatchlistReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let title = req.title.trim().to_string();
    if title.is_empty() {
        return Err(ApiError::bad_request("title is required"));
    }
    let kind = req.kind.unwrap_or_else(|| "movie".to_string());
    let pool = db_pool(&s)?;
    sqlx::query("INSERT OR IGNORE INTO watchlist (user_id, title, year, kind) VALUES (?, ?, ?, ?)")
        .bind(&user)
        .bind(&title)
        .bind(req.year)
        .bind(&kind)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"ok": true, "user": user, "title": title})),
    ))
}

pub(crate) async fn import_watchlist(
    State(s): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT title, year, kind FROM watchlist WHERE user_id = ?")
        .bind(&user)
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let mut created = 0i64;
    for row in rows {
        let title: String = row.get("title");
        let year: Option<i64> = row.try_get("year").ok();
        let kind: String = row.get("kind");
        let exists: Option<i64> =
            sqlx::query_scalar("SELECT id FROM requests WHERE lower(title) = lower(?) LIMIT 1")
                .bind(&title)
                .fetch_optional(pool)
                .await
                .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        if exists.is_some() {
            continue;
        }
        sqlx::query(
            "INSERT INTO requests (title, year, kind, status, requested_by) VALUES (?, ?, ?, 'pending', ?)",
        )
        .bind(&title)
        .bind(year)
        .bind(&kind)
        .bind(&user)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        created += 1;
    }
    Ok(Json(json!({"ok": true, "user": user, "created": created})))
}
