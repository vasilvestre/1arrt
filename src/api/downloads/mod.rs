pub mod grabs;
pub mod torrent_rules;

use super::*;

pub(crate) use grabs::*;
pub(crate) use torrent_rules::*;

/// Look up a configured instance by name and build a fresh qBittorrent
/// client for it. Only qBittorrent instances support the read-only
/// dashboard (health, live torrent list, tracker stats); other client
/// kinds answer with a 400 explaining that.
#[cfg(feature = "arr")]
pub(crate) fn qbit_client_by_name(
    s: &AppState,
    name: &str,
) -> Result<crate::download::QBittorrentClient, ApiError> {
    let cfg = s
        .download_client_cfgs
        .lock()
        .unwrap()
        .iter()
        .find(|cfg| cfg.name.eq_ignore_ascii_case(name))
        .cloned()
        .ok_or_else(|| ApiError::not_found(format!("download client not found: {name}")))?;
    if !cfg.kind.eq_ignore_ascii_case("qbittorrent") {
        return Err(ApiError::bad_request(format!(
            "the {} instance is a {} client; health, torrents and tracker-stats are qBittorrent-only",
            cfg.name, cfg.kind
        )));
    }
    Ok(crate::download::QBittorrentClient::with_paths(
        cfg.url,
        cfg.username.unwrap_or_default(),
        cfg.password.unwrap_or_default(),
        cfg.save_path,
        cfg.category,
        cfg.tags,
    ))
}

/// `GET /api/v1/download-clients/{name}/health`: one configured instance's
/// live reachability, version, and global transfer speed.
#[cfg(feature = "arr")]
pub(crate) async fn download_client_health(
    State(s): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let client = qbit_client_by_name(&s, &name)?;
    let health = client.health().await;
    Ok(Json(json!({
        "name": name,
        "reachable": health.reachable,
        "app_version": health.app_version,
        "webapi_version": health.webapi_version,
        "dl_speed": health.dl_speed,
        "up_speed": health.up_speed,
        "error": health.error,
    })))
}

/// `GET /api/v1/download-clients/{name}/torrents`: that instance's live
/// torrent list. Admin-role only (see [`require_admin`]).
#[cfg(feature = "arr")]
pub(crate) async fn download_client_torrents(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::Extension<crate::auth::CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    let client = qbit_client_by_name(&s, &name)?;
    let torrents = client.list_detailed().await.map_err(ApiError::from)?;
    let rows: Vec<serde_json::Value> = torrents
        .iter()
        .map(|t| {
            json!({
                "hash": t.hash,
                "name": t.name,
                "state": t.state,
                "progress": t.progress,
                "ratio": t.ratio,
                "size": t.size,
                "dlspeed": t.dlspeed,
                "upspeed": t.upspeed,
            })
        })
        .collect();
    Ok(Json(json!({ "name": name, "torrents": rows })))
}

/// `GET /api/v1/download-clients/{name}/tracker-stats`: aggregate
/// per-tracker counts, size and average ratio across that instance's
/// torrents. Admin-role only (see [`require_admin`]).
#[cfg(feature = "arr")]
pub(crate) async fn download_client_tracker_stats(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::Extension<crate::auth::CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    let client = qbit_client_by_name(&s, &name)?;
    let stats = client.tracker_stats().await.map_err(ApiError::from)?;
    let rows: Vec<serde_json::Value> = stats
        .iter()
        .map(|t| {
            json!({
                "host": t.host,
                "torrents": t.torrents,
                "size": t.size,
                "average_ratio": t.average_ratio,
            })
        })
        .collect();
    Ok(Json(json!({ "name": name, "trackers": rows })))
}
/// Reverse proxy in front of a download client, so another tool can reach it
/// without the real credentials. The caller proves it may use this instance
/// with that instance's `proxy_token`; onerarrt logs in with the stored
/// credentials and copies the upstream response back.
#[cfg(feature = "arr")]
pub(crate) async fn proxy_download_client(
    State(s): State<AppState>,
    Path((id, path)): Path<(i64, String)>,
    Query(query): Query<Vec<(String, String)>>,
    headers: axum::http::HeaderMap,
    method: axum::http::Method,
    body: axum::body::Bytes,
) -> Result<Response, ApiError> {
    let cfg = s
        .download_client_cfgs
        .lock()
        .unwrap()
        .iter()
        .find(|c| c.id == Some(id))
        .cloned()
        .ok_or_else(|| ApiError::not_found("download client not found"))?;

    let presented = headers
        .get("x-proxy-token")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .or_else(|| {
            query
                .iter()
                .find(|(k, _)| k == "token")
                .map(|(_, v)| v.clone())
        })
        .unwrap_or_default();
    let expected = cfg.proxy_token.clone().unwrap_or_default();
    // Reject an empty token on either side: an unset token must never match.
    if expected.is_empty() || presented.is_empty() || presented != expected {
        return Err(ApiError::unauthorized("invalid proxy token"));
    }

    // Reject traversal before touching the upstream URL.
    if path.split('/').any(|seg| seg == "..") {
        return Err(ApiError::bad_request("invalid proxy path"));
    }

    let mut target = format!("{}/{}", cfg.url.trim_end_matches('/'), path);
    if !query.is_empty() {
        let qs = query
            .iter()
            .filter(|(k, _)| k != "token")
            .map(|(k, v)| format!("{}={}", urlencode(k), urlencode(v)))
            .collect::<Vec<_>>()
            .join("&");
        if !qs.is_empty() {
            target.push('?');
            target.push_str(&qs);
        }
    }

    let client = crate::download::QBittorrentClient::with_paths(
        cfg.url.clone(),
        cfg.username.clone().unwrap_or_default(),
        cfg.password.clone().unwrap_or_default(),
        cfg.save_path.clone(),
        cfg.category.clone(),
        cfg.tags.clone(),
    );
    let cookie = client
        .session_cookie_value()
        .await
        .map_err(ApiError::from)?;

    let mut req = reqwest::Client::new()
        .request(method, &target)
        .header(reqwest::header::COOKIE, cookie);
    if let Some(ct) = headers.get(axum::http::header::CONTENT_TYPE) {
        req = req.header(reqwest::header::CONTENT_TYPE, ct.as_bytes());
    }
    if !body.is_empty() {
        req = req.body(body.to_vec());
    }
    let upstream = req
        .send()
        .await
        .map_err(|e| ApiError::bad_gateway(format!("download client proxy request failed: {e}")))?;

    let status =
        StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let content_type = upstream
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = upstream.bytes().await.map_err(|e| {
        ApiError::bad_gateway(format!("download client proxy response failed: {e}"))
    })?;

    let mut response = Response::new(axum::body::Body::from(bytes));
    *response.status_mut() = status;
    if let Some(ct) = content_type
        && let Ok(value) = axum::http::HeaderValue::from_str(&ct)
    {
        response
            .headers_mut()
            .insert(axum::http::header::CONTENT_TYPE, value);
    }
    Ok(response)
}

/// Percent-encode a query component, keeping only unreserved characters.
#[cfg(feature = "arr")]
pub(crate) fn urlencode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

// ---- qBittorrent RSS feeds and auto-download rules ----
//
// These proxy qBittorrent's own RSS reader (`rss/*` Web API v2 endpoints),
// not onerarrt's generic `rss_feeds` table. Every handler resolves the named
// download client, rejects non-qBittorrent kinds, and requires admin.

#[cfg(feature = "arr")]
pub(crate) async fn list_qbittorrent_rss_feeds(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::extract::Extension<crate::auth::CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    let client = qbit_client_by_name(&s, &name)?;
    let feeds = client.rss_items().await.map_err(ApiError::from)?;
    Ok(Json(json!(feeds)))
}

#[cfg(feature = "arr")]
#[derive(Deserialize)]
pub(crate) struct RssAddFeedReq {
    url: String,
    #[serde(default)]
    path: Option<String>,
}

#[cfg(feature = "arr")]
pub(crate) async fn add_qbittorrent_rss_feed(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::extract::Extension<crate::auth::CurrentUser>>,
    Json(req): Json<RssAddFeedReq>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    if req.url.trim().is_empty() {
        return Err(ApiError::bad_request("url is required"));
    }
    let client = qbit_client_by_name(&s, &name)?;
    client
        .rss_add_feed(req.url.trim(), req.path.as_deref())
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(json!({"ok": true}))))
}

#[cfg(feature = "arr")]
#[derive(Deserialize)]
pub(crate) struct RssRemoveItemReq {
    path: String,
}

#[cfg(feature = "arr")]
pub(crate) async fn remove_qbittorrent_rss_feed(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::extract::Extension<crate::auth::CurrentUser>>,
    Json(req): Json<RssRemoveItemReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    if req.path.trim().is_empty() {
        return Err(ApiError::bad_request("path is required"));
    }
    let client = qbit_client_by_name(&s, &name)?;
    client
        .rss_remove_item(req.path.trim())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(json!({"ok": true})))
}

#[cfg(feature = "arr")]
pub(crate) async fn list_qbittorrent_rss_rules(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::extract::Extension<crate::auth::CurrentUser>>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    let client = qbit_client_by_name(&s, &name)?;
    let rules = client.rss_rules().await.map_err(ApiError::from)?;
    let items: Vec<serde_json::Value> = rules
        .into_iter()
        .map(|(rule_name, rule)| json!({"name": rule_name, "rule": rule}))
        .collect();
    Ok(Json(json!(items)))
}

#[cfg(feature = "arr")]
#[derive(Deserialize)]
pub(crate) struct RssSetRuleReq {
    name: String,
    #[serde(default)]
    rule: crate::download::RssRule,
}

#[cfg(feature = "arr")]
pub(crate) async fn set_qbittorrent_rss_rule(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::extract::Extension<crate::auth::CurrentUser>>,
    Json(req): Json<RssSetRuleReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let client = qbit_client_by_name(&s, &name)?;
    client
        .rss_set_rule(req.name.trim(), &req.rule)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(json!({"ok": true, "name": req.name})))
}

#[cfg(feature = "arr")]
#[derive(Deserialize)]
pub(crate) struct RssRemoveRuleReq {
    name: String,
}

#[cfg(feature = "arr")]
pub(crate) async fn remove_qbittorrent_rss_rule(
    State(s): State<AppState>,
    Path(name): Path<String>,
    user: Option<axum::extract::Extension<crate::auth::CurrentUser>>,
    Json(req): Json<RssRemoveRuleReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_admin(user.as_ref().map(|axum::Extension(u)| u))?;
    if req.name.trim().is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let client = qbit_client_by_name(&s, &name)?;
    client
        .rss_remove_rule(req.name.trim())
        .await
        .map_err(ApiError::from)?;
    Ok(Json(json!({"ok": true, "name": req.name})))
}

/// Download routes the `arr` feature owns: imports, grabs, torrent rules,
/// blacklist and the qBittorrent dashboard, RSS and proxy endpoints.
pub(crate) fn routes() -> Router<AppState> {
    let mut router = Router::new();
    if crate::features::enabled("arr") {
        router = router
            .route("/api/v1/import/scan", post(scan_imports))
            .route("/api/v1/grabs", get(list_grabs))
            .route(
                "/api/v1/download-clients/{name}/health",
                get(download_client_health),
            )
            .route(
                "/api/v1/download-clients/{name}/torrents",
                get(download_client_torrents),
            )
            .route(
                "/api/v1/download-clients/{name}/tracker-stats",
                get(download_client_tracker_stats),
            )
            .route(
                "/api/v1/download-clients/{id}/proxy/{*path}",
                axum::routing::any(proxy_download_client),
            )
            .route(
                "/api/v1/download-clients/{name}/rss/feeds",
                get(list_qbittorrent_rss_feeds)
                    .post(add_qbittorrent_rss_feed)
                    .delete(remove_qbittorrent_rss_feed),
            )
            .route(
                "/api/v1/download-clients/{name}/rss/rules",
                get(list_qbittorrent_rss_rules)
                    .post(set_qbittorrent_rss_rule)
                    .delete(remove_qbittorrent_rss_rule),
            )
            .route(
                "/api/v1/torrent-rules",
                get(list_torrent_rules).post(create_torrent_rule),
            )
            .route("/api/v1/torrent-rules/{id}", delete(delete_torrent_rule))
            .route("/api/v1/torrent-rules/{id}/run", post(run_torrent_rule))
            .route("/api/v1/blacklist", get(list_blacklist).post(add_blacklist))
            .route("/api/v1/blacklist/{id}", delete(delete_blacklist));
    }
    router
}

/// Inbound webhook route, kept apart because `webhooks_in` gates it on its own.
#[cfg(feature = "webhooks_in")]
pub(crate) fn webhook_routes() -> Router<AppState> {
    Router::new().route(
        "/api/v1/webhooks/download/{client_id}",
        post(download_webhook),
    )
}
