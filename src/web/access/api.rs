//! HTTP endpoints behind Settings > Remote access.

use super::manager::Access;
use super::settings::Settings;
use crate::auth::hash_password;
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use serde::Deserialize;
use std::sync::Arc;

/// Routes to read and change the settings.
pub fn routes(access: Arc<Access>) -> Router {
    Router::new()
        .route("/api/v1/settings/access", get(show).post(update))
        .route("/api/v1/settings/access/reset", post(reset))
        .with_state(access)
}

fn view(a: &Access) -> serde_json::Value {
    let c = a.cur.read().unwrap();
    let s = &c.settings;
    let interfaces: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback() && i.ip().is_ipv4())
        .map(|i| serde_json::json!({ "name": i.name, "ip": i.ip().to_string() }))
        .collect();
    serde_json::json!({
        "source": c.source,
        "listen": s.listen,
        "allow_ips": s.allow_ips,
        "trusted_proxies": s.trusted_proxies,
        "basic_user": s.basic_user,
        "basic_password_set": s.basic_hash.is_some(),
        "basic_jellyfin": s.basic_jellyfin,
        "interfaces": interfaces,
    })
}

async fn show(State(a): State<Arc<Access>>) -> Json<serde_json::Value> {
    Json(view(&a))
}

#[derive(Deserialize)]
struct Update {
    listen: Vec<String>,
    #[serde(default)]
    allow_ips: Vec<String>,
    #[serde(default)]
    trusted_proxies: Vec<String>,
    /// Empty or missing turns basic auth off.
    #[serde(default)]
    basic_user: Option<String>,
    /// Missing keeps the current password.
    #[serde(default)]
    basic_password: Option<String>,
    #[serde(default)]
    basic_jellyfin: bool,
}

type ApiErr = (StatusCode, String);

async fn update(
    State(a): State<Arc<Access>>,
    Json(u): Json<Update>,
) -> Result<Json<serde_json::Value>, ApiErr> {
    let bad = |e: String| (StatusCode::BAD_REQUEST, e);
    let clean = |v: Vec<String>| -> Vec<String> {
        v.into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    };
    let user = u
        .basic_user
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let hash = match (&user, u.basic_password.filter(|p| !p.is_empty())) {
        (None, _) => None,
        (Some(_), Some(pw)) => Some(hash_password(&pw).map_err(&bad)?),
        (Some(_), None) => a.cur.read().unwrap().settings.basic_hash.clone(),
    };
    let new = Settings {
        listen: clean(u.listen),
        allow_ips: clean(u.allow_ips),
        trusted_proxies: clean(u.trusted_proxies),
        basic_user: user,
        basic_hash: hash,
        basic_jellyfin: u.basic_jellyfin,
    };
    let result = a.apply(new, "ui", true).await;
    let outcome = result.as_ref().map(|_| "ok").unwrap_or("rejected");
    crate::api::system::insert_audit(&a.pool, "access.update", None, "ui", outcome).await;
    result.map_err(bad)?;
    Ok(Json(view(&a)))
}

async fn reset(State(a): State<Arc<Access>>) -> Result<Json<serde_json::Value>, ApiErr> {
    let seed = a.seed.clone();
    let result = a.apply(seed, a.seed_source, false).await;
    crate::api::system::insert_audit(&a.pool, "access.reset", None, "ui", "ok").await;
    result.map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    Ok(Json(view(&a)))
}
