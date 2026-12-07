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
    let permissions = request_permissions(pool, &user).await?;
    let row = sqlx::query("SELECT max_rating FROM user_settings WHERE user_id = ?")
        .bind(&user)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let max_rating: Option<String> = row.and_then(|r| r.try_get("max_rating").ok());
    Ok(Json(json!({
        "user": user,
        "max_rating": max_rating,
        "can_request": permissions.can_request,
        "can_request_4k": permissions.can_request_4k,
        "max_quality_profile_id": permissions.max_quality_profile_id,
    })))
}

#[derive(Deserialize)]
pub(crate) struct UserSettingsReq {
    #[serde(default)]
    max_rating: Option<String>,
    #[serde(default)]
    can_request: Option<bool>,
    #[serde(default)]
    can_request_4k: Option<bool>,
    #[serde(default)]
    max_quality_profile_id: Option<String>,
}

pub(crate) async fn set_user_settings(
    State(s): State<AppState>,
    Path(user): Path<String>,
    Json(req): Json<UserSettingsReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let current = request_permissions(pool, &user).await?;
    let can_request = req.can_request.unwrap_or(current.can_request);
    let can_request_4k = req.can_request_4k.unwrap_or(current.can_request_4k);
    // An empty string clears the cap so the admin UI can remove it; an
    // absent key keeps the stored value.
    let max_quality_profile_id = match req.max_quality_profile_id {
        Some(id) if id.is_empty() => None,
        Some(id) => Some(id),
        None => current.max_quality_profile_id,
    };
    sqlx::query(
        "INSERT INTO user_settings (user_id, max_rating, can_request, can_request_4k, max_quality_profile_id, updated_at)
         VALUES (?, ?, ?, ?, ?, datetime('now'))
         ON CONFLICT(user_id) DO UPDATE SET
            max_rating=excluded.max_rating,
            can_request=excluded.can_request,
            can_request_4k=excluded.can_request_4k,
            max_quality_profile_id=excluded.max_quality_profile_id,
            updated_at=datetime('now')",
    )
    .bind(&user)
    .bind(&req.max_rating)
    .bind(i64::from(can_request))
    .bind(i64::from(can_request_4k))
    .bind(&max_quality_profile_id)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(json!({
        "ok": true,
        "user": user,
        "max_rating": req.max_rating,
        "can_request": can_request,
        "can_request_4k": can_request_4k,
        "max_quality_profile_id": max_quality_profile_id,
    })))
}

/// A user's request permissions: whether they may request at all, whether
/// they may request 4K, and an optional cap on the quality profile they may
/// target. Mirrors Overseerr/Jellyseerr's split "Request" / "Request 4K"
/// permissions and per-user quality limits.
#[derive(Debug, Clone)]
pub(crate) struct RequestPermissions {
    pub can_request: bool,
    pub can_request_4k: bool,
    pub max_quality_profile_id: Option<String>,
}

impl Default for RequestPermissions {
    fn default() -> Self {
        Self {
            can_request: true,
            can_request_4k: false,
            max_quality_profile_id: None,
        }
    }
}

/// Read a user's request permissions. A user with no row gets the defaults:
/// allowed to request, not allowed 4K, no quality cap.
pub(crate) async fn request_permissions(
    pool: &SqlitePool,
    user: &str,
) -> Result<RequestPermissions, ApiError> {
    let row = sqlx::query(
        "SELECT can_request, can_request_4k, max_quality_profile_id FROM user_settings WHERE user_id = ?",
    )
    .bind(user)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(match row {
        Some(r) => RequestPermissions {
            can_request: r.get::<i64, _>("can_request") != 0,
            can_request_4k: r.get::<i64, _>("can_request_4k") != 0,
            max_quality_profile_id: r
                .try_get::<Option<String>, _>("max_quality_profile_id")
                .ok()
                .flatten()
                .filter(|id| !id.is_empty()),
        },
        None => RequestPermissions::default(),
    })
}

/// Enforce a user's request permissions for a new request: `can_request`,
/// the separate `can_request_4k` permission, and an optional cap on the
/// requested quality profile's resolution tier.
#[cfg(feature = "arr")]
pub(crate) async fn check_request_permission(
    pool: &SqlitePool,
    user: &str,
    is_4k: bool,
    quality_profile_id: Option<&str>,
) -> Result<(), ApiError> {
    let permissions = request_permissions(pool, user).await?;
    if !permissions.can_request {
        return Err(ApiError::forbidden(format!(
            "{user} does not have permission to request media"
        )));
    }
    if is_4k && !permissions.can_request_4k {
        return Err(ApiError::forbidden(format!(
            "{user} does not have permission to request 4K media"
        )));
    }
    if let (Some(max_profile), Some(requested_profile)) = (
        permissions.max_quality_profile_id.as_deref(),
        quality_profile_id,
    ) {
        let max_tier = crate::quality::profile_tier(pool, max_profile)
            .await
            .map_err(ApiError::from)?;
        let requested_tier = crate::quality::profile_tier(pool, requested_profile)
            .await
            .map_err(ApiError::from)?;
        if requested_tier > max_tier {
            return Err(ApiError::forbidden(format!(
                "{user} is capped at quality profile {max_profile}"
            )));
        }
    }
    Ok(())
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
    user: Option<Extension<CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|Extension(user)| user))?;
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT k.id, k.name, k.scope, COALESCE(u.role, k.role) AS role, k.created_at, k.user_id, u.name AS user_name
           FROM api_keys k LEFT JOIN users u ON u.id = k.user_id
          ORDER BY k.id",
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
                "scope": r.get::<String,_>("scope"),
                "role": r.get::<String,_>("role"),
                "created_at": r.get::<String,_>("created_at"),
                "user_id": r.get::<Option<String>,_>("user_id"),
                "user_name": r.get::<Option<String>,_>("user_name"),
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
    #[serde(default)]
    user_id: Option<String>,
    /// `read` or `read_write`. Absent keeps the old behaviour: read and write.
    #[serde(default)]
    scope: Option<String>,
}

pub(crate) async fn create_api_key(
    State(s): State<AppState>,
    user: Option<Extension<CurrentUser>>,
    Json(req): Json<ApiKeyReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    require_admin(user.as_ref().map(|Extension(user)| user))?;
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let scope = match req.scope.as_deref() {
        None | Some("read_write") => "read_write",
        Some("read") => "read",
        Some(_) => return Err(ApiError::bad_request("scope must be read or read_write")),
    };
    let pool = db_pool(&s)?;
    // A bound key takes the user's role; `role` only applies to server keys.
    let (user_id, role) = match req
        .user_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(id) => {
            let owner = sqlx::query("SELECT role FROM users WHERE id = ?")
                .bind(id)
                .fetch_optional(pool)
                .await
                .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
                .ok_or_else(|| ApiError::not_found("user not found"))?;
            (Some(id.to_string()), owner.get::<String, _>("role"))
        }
        None => (None, req.role.unwrap_or_else(|| "user".to_string())),
    };
    let key = format!("onr_{}", uuid::Uuid::new_v4().simple());
    let result = sqlx::query(
        "INSERT INTO api_keys (name, key, role, user_id, scope) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(req.name.trim())
    .bind(&key)
    .bind(&role)
    .bind(&user_id)
    .bind(scope)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": result.last_insert_rowid(),
            "name": req.name,
            "scope": scope,
            "role": role,
            "user_id": user_id,
            "key": key,
        })),
    ))
}

pub(crate) async fn delete_api_key(
    State(s): State<AppState>,
    user: Option<Extension<CurrentUser>>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    require_admin(user.as_ref().map(|Extension(user)| user))?;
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

// ---- Granular per-user permissions ----
//
// `users.role` is only a binary admin/user switch. These flags add a small,
// focused amount of granularity on top of it, gating actions that already
// exist in this codebase:
//   - `allow_delete_media` gates `DELETE /api/v1/items/{id}` (mass delete /
//     trash of a library item).
//   - `allow_download` gates `GET /api/v1/items/{id}/download` (the offline
//     sync download endpoint).
// A Jellyfin-style "hide from login picker" flag was considered (per the
// gap this closes) but deliberately left out: no endpoint here lists real
// users for a login picker to hide anyone from (the Jellyfin-compat
// `/Users` endpoint is a hardcoded stub, see `src/jellyfin/mod.rs`), so that
// flag would gate nothing yet -- adding it now would be speculative.

/// Which permission to check. A fixed, closed set rather than a free-form
/// column name, so the SQL built in `require_permission` can never be
/// influenced by request input.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Permission {
    DeleteMedia,
    Download,
}

impl Permission {
    fn column(self) -> &'static str {
        match self {
            Permission::DeleteMedia => "allow_delete_media",
            Permission::Download => "allow_download",
        }
    }
}

/// Defaults mirror the binary role split that existed before this table:
/// admins could already perform these actions, regular users could not, so
/// a user with no explicit row here (e.g. every account that existed
/// before this migration) must see the same behavior as before.
fn default_permission(role: &str, permission: Permission) -> bool {
    let _ = permission; // every flag currently defaults the same way
    role == "admin"
}

/// Enforce a permission for the acting user, with admin bypass.
///
/// When no identity was resolved for this request (`current` is `None`),
/// there is no user to deny, so the check is skipped rather than failing
/// closed -- consistent with `proxy_auth` (src/web/mod.rs) itself only
/// enforcing authentication when it is configured as required.
pub(crate) async fn require_permission(
    pool: &SqlitePool,
    current: &Option<axum::Extension<CurrentUser>>,
    permission: Permission,
) -> Result<(), ApiError> {
    let Some(axum::Extension(user)) = current else {
        return Ok(());
    };
    if user.is_admin() {
        return Ok(());
    }
    // No stored id (e.g. the permissive local identity) means there is no row
    // to look up; fall back to the role default instead of querying with an
    // empty id.
    let Some(id) = user.id.as_deref() else {
        return if default_permission(&user.role, permission) {
            Ok(())
        } else {
            Err(ApiError::forbidden(format!(
                "user {} lacks the {} permission",
                user.name,
                permission.column()
            )))
        };
    };
    // sqlx requires literal query strings (it statically audits for SQL
    // injection), so the column can't be interpolated even though
    // `Permission::column` only ever returns one of two fixed names.
    let allowed: Option<i64> = match permission {
        Permission::DeleteMedia => {
            sqlx::query_scalar("SELECT allow_delete_media FROM user_permissions WHERE user_id = ?")
                .bind(id)
                .fetch_optional(pool)
                .await
        }
        Permission::Download => {
            sqlx::query_scalar("SELECT allow_download FROM user_permissions WHERE user_id = ?")
                .bind(id)
                .fetch_optional(pool)
                .await
        }
    }
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let allowed = match allowed {
        Some(value) => value != 0,
        None => default_permission(&user.role, permission),
    };
    if allowed {
        Ok(())
    } else {
        Err(ApiError::forbidden(format!(
            "user {} lacks the {} permission",
            user.name,
            permission.column()
        )))
    }
}

pub(crate) async fn get_user_permissions(
    State(s): State<AppState>,
    Path(user): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let role: String = sqlx::query_scalar("SELECT role FROM users WHERE id = ?")
        .bind(&user)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?
        .unwrap_or_else(|| "user".to_string());
    let row = sqlx::query(
        "SELECT allow_delete_media, allow_download FROM user_permissions WHERE user_id = ?",
    )
    .bind(&user)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let (allow_delete_media, allow_download) = match row {
        Some(r) => (
            r.get::<i64, _>("allow_delete_media") != 0,
            r.get::<i64, _>("allow_download") != 0,
        ),
        None => (
            default_permission(&role, Permission::DeleteMedia),
            default_permission(&role, Permission::Download),
        ),
    };
    Ok(Json(json!({
        "user": user,
        "role": role,
        "allow_delete_media": allow_delete_media,
        "allow_download": allow_download,
    })))
}

#[derive(Deserialize)]
pub(crate) struct UserPermissionsReq {
    allow_delete_media: bool,
    allow_download: bool,
}

pub(crate) async fn set_user_permissions(
    State(s): State<AppState>,
    Path(user): Path<String>,
    Json(req): Json<UserPermissionsReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    sqlx::query(
        "INSERT INTO user_permissions (user_id, allow_delete_media, allow_download, updated_at) VALUES (?, ?, ?, datetime('now'))
         ON CONFLICT(user_id) DO UPDATE SET allow_delete_media=excluded.allow_delete_media, allow_download=excluded.allow_download, updated_at=datetime('now')",
    )
    .bind(&user)
    .bind(i64::from(req.allow_delete_media))
    .bind(i64::from(req.allow_download))
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(json!({
        "ok": true,
        "user": user,
        "allow_delete_media": req.allow_delete_media,
        "allow_download": req.allow_download,
    })))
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
// Per-user player preferences.

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct PlayerSettings {
    pub quality: String,
    pub speed: String,
    pub resume_behavior: String,
    pub autoplay_next: bool,
    pub volume: f64,
    pub auto_hide: bool,
    pub audio_language: String,
    pub subtitle_language: String,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            quality: "auto".to_string(),
            speed: "balanced".to_string(),
            resume_behavior: "ask".to_string(),
            autoplay_next: true,
            volume: 0.8,
            auto_hide: true,
            audio_language: String::new(),
            subtitle_language: String::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct SettingsQuery {
    user: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct SettingsBody {
    user: Option<String>,
    #[serde(flatten)]
    settings: PlayerSettings,
}

fn user_of(value: Option<String>) -> String {
    value
        .filter(|user| !user.trim().is_empty())
        .unwrap_or_else(|| "default".to_string())
}

fn from_row(row: &sqlx::sqlite::SqliteRow) -> PlayerSettings {
    PlayerSettings {
        quality: row.get("quality"),
        speed: row.get("speed"),
        resume_behavior: row.get("resume_behavior"),
        autoplay_next: row.get::<i64, _>("autoplay_next") != 0,
        volume: row.get("volume"),
        auto_hide: row.get::<i64, _>("auto_hide") != 0,
        audio_language: row.get("audio_language"),
        subtitle_language: row.get("subtitle_language"),
    }
}

pub(crate) async fn get_player_settings(
    State(s): State<AppState>,
    Query(query): Query<SettingsQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let user = user_of(query.user);
    let row = sqlx::query("SELECT * FROM user_player_settings WHERE user_id = ?")
        .bind(&user)
        .fetch_optional(pool)
        .await
        .map_err(|error| ApiError::from(Error::Db(error.to_string())))?;
    let settings = row.as_ref().map(from_row).unwrap_or_default();
    Ok(Json(json!({
        "user": user,
        "quality": settings.quality,
        "speed": settings.speed,
        "resume_behavior": settings.resume_behavior,
        "autoplay_next": settings.autoplay_next,
        "volume": settings.volume,
        "auto_hide": settings.auto_hide,
        "audio_language": settings.audio_language,
        "subtitle_language": settings.subtitle_language,
    })))
}

pub(crate) async fn save_player_settings(
    State(s): State<AppState>,
    Json(body): Json<SettingsBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let user = user_of(body.user);
    let settings = body.settings;
    sqlx::query(
        "INSERT INTO user_player_settings
            (user_id, quality, speed, resume_behavior, autoplay_next, volume, auto_hide,
             audio_language, subtitle_language, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, datetime('now'))
         ON CONFLICT(user_id) DO UPDATE SET
            quality=excluded.quality,
            speed=excluded.speed,
            resume_behavior=excluded.resume_behavior,
            autoplay_next=excluded.autoplay_next,
            volume=excluded.volume,
            auto_hide=excluded.auto_hide,
            audio_language=excluded.audio_language,
            subtitle_language=excluded.subtitle_language,
            updated_at=datetime('now')",
    )
    .bind(&user)
    .bind(&settings.quality)
    .bind(&settings.speed)
    .bind(&settings.resume_behavior)
    .bind(i64::from(settings.autoplay_next))
    .bind(settings.volume)
    .bind(i64::from(settings.auto_hide))
    .bind(&settings.audio_language)
    .bind(&settings.subtitle_language)
    .execute(pool)
    .await
    .map_err(|error| ApiError::from(Error::Db(error.to_string())))?;
    Ok(Json(json!({"ok": true, "user": user})))
}
