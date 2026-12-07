//! `GET/POST /api/v1/plugins`: list loaded WASM notification-formatter
//! plugins and enable/disable one per notification target. See
//! `docs/interop.md` §4.4. No marketplace, no auto-update, no permissions
//! model beyond "loaded or not" — this mirrors every other admin-ish
//! endpoint in this file (notifications, users, api-keys): gated by the
//! session/auth middleware layer, not a per-handler role check, since this
//! codebase has no such extractor yet (see `docs/parity-progress.md` gap 14).

use super::*;

pub(crate) async fn list_plugins(
    State(s): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let pool = db_pool(&s)?;
    let rows = sqlx::query("SELECT id, name, plugin FROM notifications ORDER BY id")
        .fetch_all(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    let targets: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<i64, _>("id"),
                "name": r.get::<String, _>("name"),
                "plugin": r.get::<Option<String>, _>("plugin"),
            })
        })
        .collect();
    Ok(Json(json!({
        "plugins": s.plugins.list(),
        "targets": targets,
    })))
}

#[derive(Deserialize)]
pub(crate) struct SetPluginReq {
    notification_id: i64,
    /// `None`/absent disables the plugin for this target (falls back to the
    /// default JSON body); `Some(name)` must name a loaded plugin.
    #[serde(default)]
    plugin: Option<String>,
}

pub(crate) async fn set_plugin(
    State(s): State<AppState>,
    Json(req): Json<SetPluginReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if let Some(name) = &req.plugin
        && !s.plugins.is_loaded(name)
    {
        return Err(ApiError::bad_request(format!(
            "plugin \"{name}\" is not loaded"
        )));
    }
    let pool = db_pool(&s)?;
    let result = sqlx::query("UPDATE notifications SET plugin = ? WHERE id = ?")
        .bind(&req.plugin)
        .bind(req.notification_id)
        .execute(pool)
        .await
        .map_err(|e| ApiError::from(Error::Db(e.to_string())))?;
    if result.rows_affected() == 0 {
        return Err(ApiError::not_found("notification target not found"));
    }
    Ok(Json(
        json!({"ok": true, "notification_id": req.notification_id, "plugin": req.plugin}),
    ))
}
