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

#[derive(Deserialize)]
pub(crate) struct PasswordResetRequest {
    user: String,
}

pub(crate) async fn request_password_reset(
    State(s): State<AppState>,
    Json(req): Json<PasswordResetRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let token = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO password_reset_tokens (token, user_id, expires_at) VALUES (?, ?, datetime('now', '+30 minutes'))",
    )
    .bind(&token)
    .bind(req.user.trim())
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(
        json!({"ok": true, "token": token, "expires_in_minutes": 30}),
    ))
}

#[derive(Deserialize)]
pub(crate) struct PasswordResetConfirm {
    token: String,
    new_password: String,
}

pub(crate) async fn confirm_password_reset(
    State(s): State<AppState>,
    Json(req): Json<PasswordResetConfirm>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if req.new_password.len() < 8 {
        return Err(ApiError::bad_request(
            "password must be at least 8 characters",
        ));
    }
    let pool = db_pool(&s)?;
    let user: Option<String> = sqlx::query_scalar(
        "SELECT user_id FROM password_reset_tokens WHERE token = ? AND used = 0 AND expires_at >= datetime('now')",
    )
    .bind(&req.token)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let Some(user) = user else {
        return Err(ApiError::bad_request("invalid or expired reset token"));
    };
    let hash = crate::auth::hash_password(&req.new_password)
        .map_err(|e| ApiError::from(Error::Other(e)))?;
    let id = uuid::Uuid::new_v5(
        &uuid::Uuid::NAMESPACE_URL,
        format!("proxy-user:{user}").as_bytes(),
    )
    .to_string();
    sqlx::query(
        "INSERT INTO users (id, name, password_hash, updated_at) VALUES (?, ?, ?, datetime('now'))
         ON CONFLICT(name) DO UPDATE SET password_hash=excluded.password_hash, updated_at=datetime('now')",
    )
    .bind(&id)
    .bind(&user)
    .bind(&hash)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    sqlx::query("UPDATE password_reset_tokens SET used = 1 WHERE token = ?")
        .bind(&req.token)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(json!({"ok": true, "user": user})))
}

// ---- Quick Connect ----

pub(crate) async fn quickconnect_initiate(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let code = uuid::Uuid::new_v4().simple().to_string()[..8].to_uppercase();
    let secret = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO quick_connect (code, secret) VALUES (?, ?)")
        .bind(&code)
        .bind(&secret)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(json!({
        "Authenticated": false,
        "Secret": secret,
        "Code": code,
        "DeviceId": uuid::Uuid::new_v4().to_string(),
        "DeviceName": "onerarrt-client",
    })))
}

#[derive(Deserialize)]
pub(crate) struct QuickConnectAuthorize {
    code: String,
    user: String,
}

pub(crate) async fn quickconnect_authorize(
    State(s): State<AppState>,
    Json(req): Json<QuickConnectAuthorize>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let result =
        sqlx::query("UPDATE quick_connect SET status = 'authorized', user_id = ? WHERE code = ?")
            .bind(req.user.trim())
            .bind(&req.code)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found("quick connect code not found"));
    }
    Ok(Json(
        json!({"ok": true, "code": req.code, "status": "authorized"}),
    ))
}

#[derive(Deserialize)]
pub(crate) struct QuickConnectStatus {
    code: String,
}

pub(crate) async fn quickconnect_status(
    State(s): State<AppState>,
    Query(q): Query<QuickConnectStatus>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let row = sqlx::query("SELECT status, user_id FROM quick_connect WHERE code = ?")
        .bind(&q.code)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    match row {
        Some(r) => Ok(Json(json!({
            "Authenticated": r.get::<String,_>("status") == "authorized",
            "Status": r.get::<String,_>("status"),
            "User": r.try_get::<String,_>("user_id").ok(),
        }))),
        None => Err(ApiError::not_found("quick connect code not found")),
    }
}

pub(crate) async fn list_api_keys(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT id, name, role, created_at FROM api_keys ORDER BY id")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64,_>("id"),
                "name": r.get::<String,_>("name"),
                "role": r.get::<String,_>("role"),
                "created_at": r.get::<String,_>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct ApiKeyReq {
    name: String,
    #[serde(default)]
    role: Option<String>,
}

pub(crate) async fn create_api_key(
    State(s): State<AppState>,
    Json(req): Json<ApiKeyReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let key = format!("onr_{}", uuid::Uuid::new_v4().simple());
    let role = req.role.unwrap_or_else(|| "user".to_string());
    let pool = db_pool(&s)?;
    let result = sqlx::query("INSERT INTO api_keys (name, key, role) VALUES (?, ?, ?)")
        .bind(req.name.trim())
        .bind(&key)
        .bind(&role)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"id": result.last_insert_rowid(), "name": req.name, "role": role, "key": key})),
    ))
}

pub(crate) async fn delete_api_key(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    crate::db::delete_api_key(pool, id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::OK)
}

pub(crate) async fn list_users(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, name, role, auth_source, password_hash IS NOT NULL AS has_password FROM users ORDER BY name",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<String,_>("id"),
                "name": r.get::<String,_>("name"),
                "role": r.get::<String,_>("role"),
                "auth_source": r.get::<String,_>("auth_source"),
                "has_password": r.get::<i64,_>("has_password") != 0,
            })
        })
        .collect();
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub(crate) struct UserReq {
    name: String,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    password: Option<String>,
}

pub(crate) async fn create_user(
    State(s): State<AppState>,
    Json(req): Json<UserReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    let name = req.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let role = req.role.unwrap_or_else(|| "user".to_string());
    let hash = match req.password.as_deref().filter(|p| !p.is_empty()) {
        Some(password) => Some(
            crate::auth::hash_password(password).map_err(|e| ApiError::from(Error::Other(e)))?,
        ),
        None => None,
    };
    let id = uuid::Uuid::new_v5(
        &uuid::Uuid::NAMESPACE_URL,
        format!("user:{name}").as_bytes(),
    )
    .to_string();
    let pool = db_pool(&s)?;
    sqlx::query(
        "INSERT INTO users (id, name, role, auth_source, password_hash, updated_at) VALUES (?, ?, ?, 'local', ?, datetime('now'))
         ON CONFLICT(name) DO UPDATE SET role=excluded.role, password_hash=COALESCE(excluded.password_hash, users.password_hash), updated_at=datetime('now')",
    )
    .bind(&id)
    .bind(&name)
    .bind(&role)
    .bind(&hash)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({"id": id, "name": name, "role": role, "has_password": hash.is_some()})),
    ))
}

#[derive(Deserialize)]
pub(crate) struct RoleReq {
    role: String,
}

pub(crate) async fn set_user_role(
    State(s): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<RoleReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let role = req.role.trim().to_ascii_lowercase();
    if role != "admin" && role != "user" {
        return Err(ApiError::bad_request("role must be admin or user"));
    }
    let pool = db_pool(&s)?;
    let result =
        sqlx::query("UPDATE users SET role = ?, updated_at = datetime('now') WHERE id = ?")
            .bind(&role)
            .bind(&id)
            .execute(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found(format!("user not found: {id}")));
    }
    Ok(Json(json!({"ok": true, "id": id, "role": role})))
}

pub(crate) async fn delete_user(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(&id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(StatusCode::OK)
}
