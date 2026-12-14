//! Guest link administration and the guest's own status endpoint.

use super::*;
use crate::guest::{self, GuestContext, GuestError};

fn require_admin_core(current: &Option<Extension<CurrentUser>>) -> Result<(), ApiError> {
    match current {
        Some(Extension(user)) if !user.is_admin() => {
            Err(ApiError::forbidden("admin role required"))
        }
        _ => Ok(()),
    }
}

#[derive(Deserialize)]
pub(crate) struct CreateGuestLinkReq {
    #[serde(default)]
    label: String,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    item_id: Option<String>,
    #[serde(default)]
    expires_hours: Option<f64>,
    #[serde(default)]
    max_uses: Option<i64>,
    #[serde(default)]
    max_per_ip: Option<i64>,
}

pub(crate) async fn create_guest_link(
    State(s): State<AppState>,
    current: Option<Extension<CurrentUser>>,
    Json(req): Json<CreateGuestLinkReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin_core(&current)?;
    let pool = db_pool(&s)?;
    let scope = req.scope.unwrap_or_else(|| "library".to_string());
    if !matches!(scope.as_str(), "library" | "item") {
        return Err(ApiError::bad_request("scope must be library or item"));
    }
    let item_id = req.item_id.filter(|id| !id.trim().is_empty());
    if scope == "item" {
        let Some(id) = item_id.as_deref() else {
            return Err(ApiError::bad_request(
                "item_id is required for an item link",
            ));
        };
        let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM media_items WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        if exists.is_none() {
            return Err(ApiError::not_found(format!("item not found: {id}")));
        }
    } else if item_id.is_some() {
        return Err(ApiError::bad_request(
            "item_id only applies to an item link",
        ));
    }
    let hours = req.expires_hours.unwrap_or(24.0);
    if !(0.01..=(24.0 * 365.0)).contains(&hours) {
        return Err(ApiError::bad_request(
            "expires_hours must be between 0.01 and 8760",
        ));
    }
    if let Some(max) = req.max_uses
        && max < 1
    {
        return Err(ApiError::bad_request("max_uses must be at least 1 or null"));
    }
    if let Some(max) = req.max_per_ip
        && max < 1
    {
        return Err(ApiError::bad_request(
            "max_per_ip must be at least 1 or null",
        ));
    }
    let label = req.label.trim().chars().take(80).collect::<String>();
    let id = uuid::Uuid::new_v4().to_string();
    let token = guest::new_token();
    let expires_at = guest::expires_at(hours);
    sqlx::query(
        "INSERT INTO guest_links
            (id, token, label, scope, item_id, expires_at, max_uses, max_per_ip)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&token)
    .bind(&label)
    .bind(&scope)
    .bind(&item_id)
    .bind(&expires_at)
    .bind(req.max_uses)
    .bind(req.max_per_ip)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    Ok(Json(json!({
        "id": id,
        "token": token,
        "url": s.url(&format!("/g/{token}")),
        "label": label,
        "scope": scope,
        "item_id": item_id,
        "expires_at": expires_at,
        "max_uses": req.max_uses,
        "max_per_ip": req.max_per_ip,
    })))
}

pub(crate) async fn list_guest_links(
    State(s): State<AppState>,
    current: Option<Extension<CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin_core(&current)?;
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT l.id, l.label, l.scope, l.item_id,
                COALESCE(m.title, '') AS item_title,
                l.expires_at, l.max_uses, l.max_per_ip, l.revoked_at, l.created_at,
                (SELECT COUNT(*) FROM guest_sessions s WHERE s.link_id = l.id) AS uses,
                (l.expires_at <= datetime('now')) AS expired,
                (l.revoked_at IS NULL
                    AND l.expires_at > datetime('now')
                    AND (l.max_uses IS NULL
                        OR (SELECT COUNT(*) FROM guest_sessions s WHERE s.link_id = l.id) < l.max_uses)
                ) AS active
         FROM guest_links l
         LEFT JOIN media_items m ON m.id = l.item_id
         ORDER BY l.created_at DESC, l.id DESC",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let links: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<String, _>("id"),
                "label": r.try_get::<String, _>("label").unwrap_or_default(),
                "scope": r.try_get::<String, _>("scope").unwrap_or_default(),
                "item_id": r.try_get::<Option<String>, _>("item_id").ok().flatten(),
                "item_title": r.try_get::<String, _>("item_title").ok(),
                "expires_at": r.get::<String, _>("expires_at"),
                "max_uses": r.try_get::<Option<i64>, _>("max_uses").ok().flatten(),
                "max_per_ip": r.try_get::<Option<i64>, _>("max_per_ip").ok().flatten(),
                "uses": r.try_get::<i64, _>("uses").unwrap_or(0),
                "revoked_at": r.try_get::<Option<String>, _>("revoked_at").ok().flatten(),
                "expired": r.try_get::<i64, _>("expired").unwrap_or(0) != 0,
                "active": r.try_get::<i64, _>("active").unwrap_or(0) != 0,
                "created_at": r.get::<String, _>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!(links)))
}

pub(crate) async fn revoke_guest_link(
    State(s): State<AppState>,
    current: Option<Extension<CurrentUser>>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin_core(&current)?;
    let pool = db_pool(&s)?;
    let result = sqlx::query(
        "UPDATE guest_links SET revoked_at = datetime('now') WHERE id = ? AND revoked_at IS NULL",
    )
    .bind(&id)
    .execute(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if result.rows_affected() == 0 {
        let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM guest_links WHERE id = ?")
            .bind(&id)
            .fetch_optional(pool)
            .await
            .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
        if exists.is_none() {
            return Err(ApiError::not_found(format!("guest link not found: {id}")));
        }
    }
    // Keep the session rows so an already-open guest gets the "revoked" state
    // instead of "not found"; resolve_session refuses a revoked link.
    Ok(Json(json!({"ok": true, "id": id})))
}

pub(crate) async fn list_guest_sessions(
    State(s): State<AppState>,
    current: Option<Extension<CurrentUser>>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin_core(&current)?;
    let pool = db_pool(&s)?;
    let rows = sqlx::query(
        "SELECT id, ip, created_at, last_seen FROM guest_sessions
         WHERE link_id = ? ORDER BY created_at DESC",
    )
    .bind(&id)
    .fetch_all(pool)
    .await
    .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let sessions: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<String, _>("id"),
                "ip": r.try_get::<Option<String>, _>("ip").ok().flatten(),
                "created_at": r.get::<String, _>("created_at"),
                "last_seen": r.get::<String, _>("last_seen"),
            })
        })
        .collect();
    Ok(Json(json!(sessions)))
}

pub(crate) async fn stop_guest_session(
    State(s): State<AppState>,
    current: Option<Extension<CurrentUser>>,
    Path((link, session)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin_core(&current)?;
    let pool = db_pool(&s)?;
    sqlx::query("DELETE FROM guest_progress WHERE session_id = ?")
        .bind(&session)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let result = sqlx::query("DELETE FROM guest_sessions WHERE id = ? AND link_id = ?")
        .bind(&session)
        .bind(&link)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found("guest session not found"));
    }
    Ok(Json(json!({"ok": true})))
}

pub(crate) async fn guest_status(
    State(s): State<AppState>,
    ctx: Option<Extension<GuestContext>>,
    error: Option<Extension<GuestError>>,
) -> impl IntoResponse {
    let body = if let Some(Extension(ctx)) = ctx {
        let language = if let Some(db) = &s.db {
            sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = 'ui_language'")
                .fetch_optional(db)
                .await
                .ok()
                .flatten()
                .unwrap_or_default()
        } else {
            String::new()
        };
        json!({
            "guest": true,
            "label": ctx.label,
            "scope": ctx.scope,
            "item_id": ctx.item_id,
            "expires_at": ctx.expires_at,
            "session_id": ctx.session_id,
            "language": language,
        })
    } else if let Some(Extension(error)) = error {
        json!({
            "guest": true,
            "error": error.code(),
        })
    } else {
        json!({"guest": false})
    };
    // A cached "guest": false would make the app load the admin shell while
    // the guest cookie is attached, so every later call answers 403.
    (
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(body),
    )
}
