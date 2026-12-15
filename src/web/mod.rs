use crate::config::Config;
#[cfg(feature = "platform")]
use crate::features;
#[cfg(feature = "media")]
use axum::routing::{any, post};
use axum::{
    Router,
    extract::{ConnectInfo, MatchedPath, Request, State},
    http::{Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use prometheus::{
    Encoder, HistogramOpts, HistogramVec, IntCounter, IntCounterVec, IntGauge, Registry,
    TextEncoder,
};
use rust_embed::RustEmbed;
use sqlx::Row;
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::net::IpAddr;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::time::Instant;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{NotForContentType, Predicate, SizeAbove};

#[derive(RustEmbed)]
#[folder = "assets/"]
struct Assets;

/// Prometheus collectors exposed on `GET /metrics`.
#[derive(Clone)]
pub struct Metrics {
    registry: Registry,
    jobs_total: IntCounter,
    downloads_active: IntGauge,
    transcodes_active: IntGauge,
    api_requests_total: IntCounterVec,
    api_latency_seconds: HistogramVec,
}

impl Metrics {
    /// Create the registry and register every collector.
    pub fn new() -> Result<Self, prometheus::Error> {
        let registry = Registry::new();
        let jobs_total = IntCounter::new("jobs_total", "Total jobs processed")?;
        let downloads_active = IntGauge::new("downloads_active", "Downloads in progress")?;
        let transcodes_active = IntGauge::new("transcodes_active", "Transcode sessions running")?;
        let api_requests_total = IntCounterVec::new(
            prometheus::Opts::new(
                "api_requests_total",
                "HTTP requests by method, path and status",
            ),
            &["method", "path", "status"],
        )?;
        let api_latency_seconds = HistogramVec::new(
            HistogramOpts::new("api_latency_seconds", "HTTP request latency in seconds"),
            &["method", "path"],
        )?;

        registry.register(Box::new(jobs_total.clone()))?;
        registry.register(Box::new(downloads_active.clone()))?;
        registry.register(Box::new(transcodes_active.clone()))?;
        registry.register(Box::new(api_requests_total.clone()))?;
        registry.register(Box::new(api_latency_seconds.clone()))?;

        Ok(Self {
            registry,
            jobs_total,
            downloads_active,
            transcodes_active,
            api_requests_total,
            api_latency_seconds,
        })
    }

    /// Render the registry in the Prometheus text exposition format.
    pub fn render(&self) -> Result<String, prometheus::Error> {
        let mut buffer = Vec::new();
        TextEncoder::new().encode(&self.registry.gather(), &mut buffer)?;
        Ok(String::from_utf8_lossy(&buffer).into_owned())
    }

    /// Count one processed job.
    pub fn inc_jobs(&self) {
        self.jobs_total.inc();
    }

    /// Set the number of downloads in progress.
    pub fn set_downloads_active(&self, value: i64) {
        self.downloads_active.set(value);
    }

    /// Set the number of running transcodes.
    pub fn set_transcodes_active(&self, value: i64) {
        self.transcodes_active.set(value);
    }

    fn record_request(&self, method: &str, path: &str, status: u16, seconds: f64) {
        let status = status.to_string();
        self.api_requests_total
            .with_label_values(&[method, path, &status])
            .inc();
        self.api_latency_seconds
            .with_label_values(&[method, path])
            .observe(seconds);
    }
}

/// Per-IP request counter used to throttle abusive clients.
#[derive(Clone)]
pub struct RateLimiter {
    limit: u32,
    window: Duration,
    hits: Arc<Mutex<HashMap<IpAddr, (u32, Instant)>>>,
}

impl RateLimiter {
    pub fn new(limit: u32, window: Duration) -> Self {
        Self {
            limit,
            window,
            hits: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn allow(&self, ip: IpAddr) -> bool {
        let mut hits = self.hits.lock().unwrap_or_else(|p| p.into_inner());
        let now = Instant::now();
        let entry = hits.entry(ip).or_insert((0, now));
        if now.duration_since(entry.1) >= self.window {
            *entry = (0, now);
        }
        entry.0 += 1;
        entry.0 <= self.limit
    }
}

async fn rate_limit(State(limiter): State<RateLimiter>, request: Request, next: Next) -> Response {
    // Debug builds are the local dev server. The UI, hot reload and tests poll
    // faster than any human, so throttling them only produces spurious 429s.
    // Release builds keep the per-IP limit.
    if cfg!(debug_assertions) {
        return next.run(request).await;
    }
    // Limit the resolved client (the real address behind a trusted proxy), not
    // the proxy itself. Loopback is the local user and is never throttled: one
    // UI load makes ~30 requests, so a few reloads would otherwise lock them out.
    let ip = request
        .extensions()
        .get::<access::Client>()
        .and_then(|client| client.ip)
        .or_else(|| {
            request
                .extensions()
                .get::<ConnectInfo<SocketAddr>>()
                .map(|ConnectInfo(addr)| addr.ip())
        });
    if let Some(ip) = ip
        && !ip.is_loopback()
        && !limiter.allow(ip)
    {
        return (StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded").into_response();
    }
    next.run(request).await
}

/// Reverse-proxy and OIDC identity wiring.
#[derive(Clone)]
pub struct ProxyAuth {
    pool: SqlitePool,
    required: bool,
}

impl ProxyAuth {
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            required: std::env::var("ONERARRT_REQUIRE_AUTH").as_deref() == Ok("1"),
        }
    }
}

fn header_pairs(headers: &axum::http::HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_string(), value.to_string()))
        })
        .collect()
}

fn request_identity(headers: &axum::http::HeaderMap) -> Option<crate::auth::proxy::ProxyIdentity> {
    let pairs = header_pairs(headers);
    if let Some(identity) = crate::auth::proxy::from_headers(&pairs) {
        return Some(identity);
    }
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())?;
    crate::auth::proxy::from_bearer(token)
}

async fn api_key_identity(
    pool: &SqlitePool,
    headers: &axum::http::HeaderMap,
) -> Option<crate::auth::proxy::ProxyIdentity> {
    let key = headers
        .get("x-api-key")
        .and_then(|value| value.to_str().ok())?
        .trim();
    if key.is_empty() {
        return None;
    }
    let row = sqlx::query("SELECT name, role FROM api_keys WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await
        .ok()??;
    let name: String = row.try_get("name").ok()?;
    let role: String = row.try_get("role").ok()?;
    Some(crate::auth::proxy::ProxyIdentity {
        user: format!("api:{name}"),
        groups: if role == "admin" {
            vec!["admin".to_string()]
        } else {
            Vec::new()
        },
    })
}

fn guest_item_id(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/api/v1/items/")?;
    let id = rest.split('/').next()?;
    if id.is_empty() || id == "latest" {
        return None;
    }
    Some(id.to_string())
}

fn guest_redirect(location: String, cookie: Option<(String, i64)>, base: &str) -> Response {
    let mut response = Response::new(axum::body::Body::empty());
    *response.status_mut() = StatusCode::FOUND;
    let headers_out = response.headers_mut();
    if let Ok(location) = axum::http::HeaderValue::from_str(&location) {
        headers_out.insert(header::LOCATION, location);
    }
    headers_out.insert(
        "referrer-policy",
        axum::http::HeaderValue::from_static("no-referrer"),
    );
    headers_out.insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    if let Some((token, max_age)) = cookie {
        let cookie_path = if base.is_empty() {
            "/".to_string()
        } else {
            base.to_string()
        };
        let cookie = format!(
            "onr_guest={token}; Path={cookie_path}; HttpOnly; SameSite=Lax; Max-Age={}",
            max_age.max(0)
        );
        if let Ok(cookie) = axum::http::HeaderValue::from_str(&cookie) {
            headers_out.append(header::SET_COOKIE, cookie);
        }
    }
    response
}

async fn guest_redeem(
    pool: SqlitePool,
    token: String,
    method: axum::http::Method,
    headers: axum::http::HeaderMap,
    client: Option<axum::Extension<access::Client>>,
    base: String,
) -> Response {
    let root = if base.is_empty() {
        "/".to_string()
    } else {
        format!("{base}/")
    };
    // A link preview (Discord, Slack, Telegram) fetches the URL without a
    // person opening it. It must not spend a use or the per-IP slot.
    if method == Method::HEAD || crate::guest::is_preview_bot(&headers) {
        return guest_redirect(root, None, &base);
    }
    let existing = crate::guest::cookie(&headers, "onr_guest");
    let ip = client
        .and_then(|axum::Extension(client)| client.ip)
        .map(|ip| ip.to_string());
    let outcome = crate::guest::redeem(&pool, &token, ip.as_deref(), existing.as_deref()).await;
    match outcome {
        Ok(crate::guest::Redeem::New {
            session_token,
            max_age,
            ..
        })
        | Ok(crate::guest::Redeem::Reused {
            session_token,
            max_age,
            ..
        }) => guest_redirect(root, Some((session_token, max_age)), &base),
        Err(error) => guest_redirect(format!("{root}?guest_error={}", error.code()), None, &base),
    }
}

async fn proxy_auth(State(auth): State<ProxyAuth>, mut request: Request, next: Next) -> Response {
    let path = request.uri().path().to_string();
    if path.starts_with("/g/") {
        return next.run(request).await;
    }
    // A guest cookie is its own credential. An invalid one is refused rather
    // than falling through to the permissive local-admin identity.
    if let Some(token) = crate::guest::cookie(request.headers(), "onr_guest") {
        match crate::guest::resolve_session(&auth.pool, &token).await {
            Ok(ctx) => {
                let method = request.method().clone();
                // The app shell and its assets stay reachable so the guest
                // page renders; the API goes through its own allowlist.
                let allowed = if path.starts_with("/api/v1") {
                    crate::guest::allows(&method, &path)
                } else {
                    method == Method::GET && crate::guest::static_allowed(&path)
                };
                if !allowed {
                    return (
                        StatusCode::FORBIDDEN,
                        axum::Json(serde_json::json!({"error": "guest access is view-only"})),
                    )
                        .into_response();
                }
                if path.starts_with("/api/v1")
                    && let Some(item_id) = guest_item_id(&path)
                    && !crate::guest::item_allowed(&auth.pool, &ctx, &item_id).await
                {
                    return (
                        StatusCode::NOT_FOUND,
                        axum::Json(serde_json::json!({
                            "error": "item is not available to this guest"
                        })),
                    )
                        .into_response();
                }
                let session_id = ctx.session_id.clone();
                let label = if ctx.label.is_empty() {
                    "guest".to_string()
                } else {
                    ctx.label.clone()
                };
                request.extensions_mut().insert(crate::auth::CurrentUser {
                    id: Some(format!("guest:{session_id}")),
                    name: format!("guest:{label}"),
                    role: "guest".to_string(),
                });
                request.extensions_mut().insert(ctx);
                return next.run(request).await;
            }
            Err(error) => {
                if path.starts_with("/api/v1") && path != "/api/v1/guest" {
                    return (
                        StatusCode::UNAUTHORIZED,
                        axum::Json(serde_json::json!({
                            "error": "guest access ended",
                            "guest_error": error.code(),
                        })),
                    )
                        .into_response();
                }
                request.extensions_mut().insert(crate::auth::CurrentUser {
                    id: None,
                    name: "guest".to_string(),
                    role: "guest".to_string(),
                });
                request.extensions_mut().insert(error);
                return next.run(request).await;
            }
        }
    }
    // Forwarded identity headers are only believed from a trusted proxy;
    // otherwise any remote client could claim to be an admin.
    let trusted = request
        .extensions()
        .get::<access::Client>()
        .is_none_or(|c| c.trusted_proxy);
    let mut identity = if trusted {
        request_identity(request.headers())
    } else {
        None
    };
    if identity.is_none() {
        identity = api_key_identity(&auth.pool, request.headers()).await;
    }
    let method = request.method().as_str().to_owned();
    let protected = path.starts_with("/api/v1");
    match identity {
        Some(identity) => {
            let name = identity.user.clone();
            let role = if identity.groups.iter().any(|g| g == "admin") {
                "admin"
            } else {
                "user"
            };
            let id = uuid::Uuid::new_v5(
                &uuid::Uuid::NAMESPACE_URL,
                format!("proxy-user:{name}").as_bytes(),
            )
            .to_string();
            let _ = sqlx::query(
                "INSERT INTO users (id, name, role, auth_source, updated_at) VALUES (?, ?, ?, 'proxy', datetime('now'))
                 ON CONFLICT(name) DO UPDATE SET role=excluded.role, updated_at=datetime('now')",
            )
            .bind(&id)
            .bind(&name)
            .bind(role)
            .execute(&auth.pool)
            .await;
            // Let downstream handlers (e.g. admin-only actions) read who this is
            // and what they belong to, without re-parsing headers themselves.
            request.extensions_mut().insert(crate::auth::CurrentUser {
                id: Some(id.clone()),
                name: name.clone(),
                role: role.to_string(),
            });
            let mut response = next.run(request).await;
            if let Ok(value) = axum::http::HeaderValue::from_str(&name) {
                response.headers_mut().insert("x-onerarrt-user", value);
            }
            response
        }
        None => {
            if auth.required && protected {
                tracing::warn!(
                    method = %method, path = %path,
                    "access denied: proxy authentication required"
                );
                return (StatusCode::UNAUTHORIZED, "authentication required").into_response();
            }
            // A local install with no auth configured treats the caller as a
            // local admin, so admin-only actions still work without a proxy.
            request.extensions_mut().insert(crate::auth::CurrentUser {
                id: None,
                name: "local".into(),
                role: "admin".into(),
            });
            next.run(request).await
        }
    }
}

/// Build the HTTP router. `pool` backs the readiness probe; `metrics` backs
/// `GET /metrics` and the request middleware.
pub fn router(state: crate::api::AppState, pool: SqlitePool, metrics: Metrics) -> Router {
    let access = Arc::new(access::Access::new(pool.clone()));
    router_with_access(state, pool, metrics, access)
}

pub fn router_with_access(
    state: crate::api::AppState,
    pool: SqlitePool,
    metrics: Metrics,
    access: Arc<access::Access>,
) -> Router {
    let readiness_pool = pool.clone();
    let metrics_state = metrics.clone();
    let guest_base = state
        .config
        .as_ref()
        .map(|config| config.url_base.clone())
        .unwrap_or_default();
    #[cfg(all(feature = "media", feature = "platform"))]
    let scan_progress = state.scan_progress.clone();
    #[cfg_attr(not(any(feature = "media", feature = "platform")), allow(unused_mut))]
    let mut app = Router::new()
        .route("/healthz", get(healthz))
        .route(
            "/readyz",
            get(move || {
                let pool = readiness_pool.clone();
                async move { readyz(pool).await }
            }),
        )
        .route(
            "/metrics",
            get(move || {
                let metrics = metrics_state.clone();
                async move { metrics_endpoint(metrics).await }
            }),
        )
        .merge(crate::api::router_with_state(state))
        .merge(access::routes(access.clone()));
    #[cfg(feature = "media")]
    {
        let dlna_pool = pool.clone();
        app = app
            .route("/dlna/description.xml", get(dlna_description))
            .route(
                "/dlna/control",
                post(move |headers: axum::http::HeaderMap, body: String| {
                    let pool = dlna_pool.clone();
                    async move { dlna_control(pool, headers, body).await }
                }),
            )
            .route("/dlna/scpd.xml", get(dlna_scpd))
            .route("/dlna/event", any(dlna_event))
            .route("/dlna/cm/scpd.xml", get(dlna_cm_scpd))
            .route("/dlna/cm/control", post(dlna_cm_control))
            .route("/dlna/cm/event", any(dlna_cm_event));
    }
    #[cfg(feature = "platform")]
    if features::enabled("platform") {
        let (jellyfin_events, _) = tokio::sync::broadcast::channel(64);
        #[cfg(feature = "media")]
        {
            let forward = jellyfin_events.clone();
            let mut scan_rx = scan_progress.subscribe();
            tokio::spawn(async move {
                while let Ok(progress) = scan_rx.recv().await {
                    let value = serde_json::json!({
                        "MessageType": "ScanProgress",
                        "Data": progress,
                    });
                    let event = crate::jellyfin::Event {
                        target: None,
                        value,
                    };
                    let _ = forward.send(event);
                }
            });
        }
        app = app.merge(crate::jellyfin::router_with_pool_events(
            pool.clone(),
            jellyfin_events,
        ));
    }
    let guest_pool = pool.clone();
    app = app.route(
        "/g/{token}",
        get(
            move |axum::extract::Path(token): axum::extract::Path<String>,
                  method: axum::http::Method,
                  headers: axum::http::HeaderMap,
                  client: Option<axum::Extension<access::Client>>| {
                let pool = guest_pool.clone();
                let base = guest_base.clone();
                async move { guest_redeem(pool, token, method, headers, client, base).await }
            },
        ),
    );
    app.fallback(get(static_handler))
        .layer(middleware::from_fn(request_id))
        .layer(middleware::from_fn_with_state(metrics, track_metrics))
        .layer(middleware::from_fn_with_state(
            RateLimiter::new(300, Duration::from_secs(60)),
            rate_limit,
        ))
        .layer(middleware::from_fn_with_state(
            ProxyAuth::new(pool.clone()),
            proxy_auth,
        ))
        .layer(middleware::from_fn_with_state(access, access::middleware))
        .layer(compression())
        .layer(middleware::from_fn(request_log))
}

/// Compress text the browser has to download, never media. A 13 MB wasm bundle is
/// about 4 MB gzipped; a video segment is already compressed.
fn compression() -> CompressionLayer<impl Predicate> {
    CompressionLayer::new().compress_when(
        SizeAbove::new(1024)
            .and(NotForContentType::GRPC)
            .and(NotForContentType::IMAGES)
            .and(NotForContentType::SSE)
            .and(NotForContentType::new("video/"))
            .and(NotForContentType::new("audio/")),
    )
}

pub async fn serve(cfg: Config) -> anyhow::Result<()> {
    let mut cfg = cfg;
    #[cfg(feature = "media")]
    crate::media::streaming::cleanup_stale_dirs(crate::media::streaming::transcode_base());
    let pool = crate::db::connect(&cfg)
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    // A base_url saved from Settings > Remote access overrides config.toml's,
    // and must match what `state` reports to clients and what `mount` below
    // wraps the router in, so resolve it before anything else reads it.
    cfg.url_base = access::peek_url_base(&pool, &cfg.url_base).await;
    let state = crate::api::AppState::from_pool_with_config(pool.clone(), &cfg)
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let metrics = Metrics::new().map_err(|e| anyhow::anyhow!(e.to_string()))?;
    #[cfg(feature = "media")]
    crate::api::library::extras::load_naming_templates(&pool).await;
    #[cfg(feature = "media")]
    {
        let pool_watch = pool.clone();
        let cfg_watch = cfg.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                crate::media::watch::run_due(&pool_watch, &cfg_watch).await;
            }
        });
    }
    #[cfg(feature = "media")]
    {
        // Background scheduler for scheduled tasks.
        let pool_sched = pool.clone();
        let cfg_sched = cfg.clone();
        tokio::spawn(async move {
            use sqlx::Row;
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                let rows = match sqlx::query("SELECT id, kind, interval_seconds, last_run, enabled FROM scheduled_tasks WHERE enabled = 1")
                    .fetch_all(&pool_sched)
                    .await
                {
                    Ok(r) => r,
                    Err(_) => continue,
                };
                let now = chrono::Utc::now();
                for row in rows {
                    let id: i64 = row.get("id");
                    let kind: String = row.get("kind");
                    let interval: i64 = row.get("interval_seconds");
                    let last_run: Option<String> = row.try_get("last_run").ok();
                    let due = match last_run {
                        Some(lr) => chrono::DateTime::parse_from_rfc3339(&lr)
                            .map(|dt| {
                                (now - dt.with_timezone(&chrono::Utc)).num_seconds() >= interval
                            })
                            .unwrap_or(true),
                        None => true,
                    };
                    if !due {
                        continue;
                    }
                    if kind == "scan" {
                        let _ = crate::media::scan::run(&pool_sched, &cfg_sched, false).await;
                    }
                    #[cfg(feature = "arr")]
                    if kind == "rss" {
                        crate::api::arr::release_settings::run_rss_sync(&pool_sched).await;
                    }
                    if kind == "backup" {
                        let out = std::path::PathBuf::from("backups");
                        let _ = crate::db::backup(&cfg_sched, &out).await;
                    }
                    let _ = sqlx::query(
                        "UPDATE scheduled_tasks SET last_run = datetime('now') WHERE id = ?",
                    )
                    .bind(id)
                    .execute(&pool_sched)
                    .await;
                }
            }
        });
    }
    #[cfg(feature = "media")]
    if std::env::var("ONERARRT_DLNA").as_deref() == Ok("1") {
        let base = format!("http://{}", cfg.bind);
        tokio::spawn(async move {
            crate::media::dlna::serve_responder(base).await;
        });
    }
    #[cfg(feature = "arr")]
    {
        let pool_sources = pool.clone();
        let pool_rss = pool.clone();
        let pool_rules = pool.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                crate::api::arr::release_settings::run_due_trash_sources(&pool_sources).await;
                crate::api::arr::release_settings::run_due_rss_sync(&pool_rss).await;
                if let Err(err) =
                    crate::api::downloads::torrent_rules::run_torrent_rules(&pool_rules).await
                {
                    tracing::warn!("torrent rules run failed: {err}");
                }
            }
        });
    }
    #[cfg(feature = "arr")]
    crate::api::downloads::grabs::spawn_pipeline(state.clone());
    #[cfg(feature = "media")]
    {
        // Titles and years the scan matched before translations were stored.
        let localized = state.clone();
        tokio::spawn(async move {
            crate::api::library::metadata::backfill_translations(&localized).await;
        });
    }
    #[cfg(feature = "arr")]
    {
        // Webhook notifications for the download pipeline.
        use crate::download::pipeline::Event;
        let mut events = state.pipeline.subscribe();
        let pool_notify = pool.clone();
        #[cfg(feature = "plugins")]
        let plugins_notify = state.plugins.clone();
        tokio::spawn(async move {
            while let Ok(event) = events.recv().await {
                let name = match event {
                    Event::Grabbed { .. } => "download.grabbed",
                    Event::Imported { .. } => "download.imported",
                    Event::Failed { .. } => "download.failed",
                };
                let payload = serde_json::to_value(&event).unwrap_or_default();
                #[cfg(feature = "plugins")]
                crate::notifications::dispatch(&pool_notify, name, payload, &plugins_notify).await;
                #[cfg(not(feature = "plugins"))]
                crate::notifications::dispatch(&pool_notify, name, payload).await;
            }
        });
    }
    let access = access::Access::load(pool.clone(), &cfg).await;
    let app = mount(
        router_with_access(state, pool, metrics, access.clone()),
        &cfg.url_base,
    );
    access.start(app).await?;
    // Listeners run as tasks (the UI can change them); keep the process alive.
    std::future::pending::<()>().await;
    Ok(())
}

/// Serve `app` under `base` (the normalized `url_base`), for a reverse proxy that
/// forwards `/base/...` unchanged. Inner routes and middleware see paths without
/// the prefix. `base` itself redirects to `base/`: the UI loads its files and calls
/// the API with relative URLs, which only resolve under the prefix from there.
pub fn mount(app: Router, base: &str) -> Router {
    if base.is_empty() {
        return app;
    }
    let base = base.to_string();
    Router::new().fallback(move |mut request: Request| {
        let (app, base) = (app.clone(), base.clone());
        async move {
            let uri = request.uri();
            let query = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
            let Some(rest) = uri.path().strip_prefix(&base) else {
                return StatusCode::NOT_FOUND.into_response();
            };
            if rest.is_empty() {
                let to = format!("{base}/{query}");
                return axum::response::Redirect::permanent(&to).into_response();
            }
            if !rest.starts_with('/') {
                return StatusCode::NOT_FOUND.into_response();
            }
            let Ok(inner) = format!("{rest}{query}").parse() else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            *request.uri_mut() = inner;
            tower::ServiceExt::oneshot(app, request)
                .await
                .into_response()
        }
    })
}

/// Log every request with its outcome. API and Jellyfin traffic stays at INFO
/// so connection problems show in the server log; static assets stay at DEBUG.
async fn request_log(request: Request, next: Next) -> Response {
    let method = request.method().as_str().to_owned();
    // Keep only the path: Jellyfin clients pass tokens and API keys in the query.
    let path = request.uri().path().to_owned();
    let client = log_client(&request);
    let user_agent = request
        .headers()
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("-")
        .to_owned();
    let origin = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("-")
        .to_owned();
    let start = Instant::now();
    let response = next.run(request).await;
    let status = response.status().as_u16();
    let elapsed_ms = start.elapsed().as_millis() as u64;
    if status >= 500 {
        tracing::error!(
            method = %method, path = %path, status, elapsed_ms, client = %client,
            origin = %origin, user_agent = %user_agent, "request failed"
        );
    } else if status >= 400 {
        tracing::warn!(
            method = %method, path = %path, status, elapsed_ms, client = %client,
            origin = %origin, user_agent = %user_agent, "request rejected"
        );
    } else if is_api_path(&path) {
        tracing::info!(
            method = %method, path = %path, status, elapsed_ms, client = %client,
            "request"
        );
    } else {
        tracing::debug!(method = %method, path = %path, status, elapsed_ms, client = %client);
    }
    response
}

fn log_client(request: &Request) -> String {
    if let Some(forwarded) = request
        .headers()
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.rsplit(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return forwarded.to_owned();
    }
    request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip().to_string())
        .unwrap_or_else(|| "-".to_owned())
}

/// Top-level Jellyfin route names, matched without case because Jellyfin
/// clients mix `/Users/Public` and `/users/public`.
pub(crate) fn is_jellyfin_root(segment: &str) -> bool {
    matches!(
        segment.to_ascii_lowercase().as_str(),
        "audio"
            | "branding"
            | "collections"
            | "emby"
            | "genres"
            | "items"
            | "library"
            | "persons"
            | "playlists"
            | "quickconnect"
            | "sessions"
            | "shows"
            | "socket"
            | "studios"
            | "syncplay"
            | "system"
            | "userviews"
            | "users"
            | "videos"
    )
}

/// API, Jellyfin and DLNA paths are worth a line in the default log; static
/// assets are not.
fn is_api_path(path: &str) -> bool {
    if path.starts_with("/api/") || path.starts_with("/dlna/") {
        return true;
    }
    let segment = path.trim_start_matches('/').split('/').next().unwrap_or("");
    segment.starts_with(|c: char| c.is_ascii_uppercase()) || is_jellyfin_root(segment)
}

/// Record method, matched path, status and duration for every request.
async fn track_metrics(State(metrics): State<Metrics>, request: Request, next: Next) -> Response {
    let method = request.method().as_str().to_owned();
    // Prefer the matched route so `/api/v1/items/{id}` does not create one
    // series per id. Fall back to the raw path for unmatched requests.
    let path = request
        .extensions()
        .get::<MatchedPath>()
        .map(|matched| matched.as_str().to_owned())
        .unwrap_or_else(|| request.uri().path().to_owned());
    let start = Instant::now();
    let response = next.run(request).await;
    let elapsed = start.elapsed().as_secs_f64();
    metrics.record_request(&method, &path, response.status().as_u16(), elapsed);
    response
}

async fn metrics_endpoint(metrics: Metrics) -> Response {
    match metrics.render() {
        Ok(body) => (
            [(
                header::CONTENT_TYPE,
                "text/plain; version=0.0.4; charset=utf-8",
            )],
            body,
        )
            .into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

#[cfg(feature = "media")]
async fn dlna_description(request: Request) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("127.0.0.1:8096")
        .to_string();
    let xml = crate::media::dlna::device_description(&format!("http://{host}"));
    ([(header::CONTENT_TYPE, "text/xml; charset=utf-8")], xml).into_response()
}

#[cfg(feature = "media")]
async fn dlna_control(pool: SqlitePool, headers: axum::http::HeaderMap, body: String) -> Response {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("127.0.0.1:8096");
    let base_url = format!("http://{host}");
    for action in [
        "GetSearchCapabilities",
        "GetSortCapabilities",
        "GetSystemUpdateID",
    ] {
        if body.contains(action)
            && let Some(envelope) = crate::media::dlna::capability_envelope(action)
        {
            return (
                [(header::CONTENT_TYPE, "text/xml; charset=utf-8")],
                envelope,
            )
                .into_response();
        }
    }
    let is_browse = body.contains("Browse");
    let object_id = crate::media::dlna::browse_object_id(&body);
    let (didl, number) = if !is_browse {
        (crate::media::dlna::didl_lite(&base_url, &[]), 0)
    } else if object_id == "0" || object_id.is_empty() {
        let rows = sqlx::query("SELECT DISTINCT kind FROM media_items ORDER BY kind")
            .fetch_all(&pool)
            .await
            .unwrap_or_default();
        let containers: Vec<(String, String)> = rows
            .iter()
            .map(|r| {
                let kind: String = r.get("kind");
                (kind.to_ascii_lowercase(), kind)
            })
            .collect();
        let number = containers.len();
        (crate::media::dlna::didl_containers(&containers), number)
    } else {
        let kind = match object_id.as_str() {
            "movies" => "Movie",
            "series" | "tv" => "Series",
            "anime" => "Anime",
            "music" => "Music",
            _ => "",
        };
        let rows = sqlx::query(
            "SELECT id, title, path FROM media_items WHERE lower(kind) = lower(?) ORDER BY title COLLATE NOCASE LIMIT 200",
        )
        .bind(kind)
        .fetch_all(&pool)
        .await
        .unwrap_or_default();
        let items: Vec<(String, String, String)> = rows
            .iter()
            .map(|r| (r.get("id"), r.get("title"), r.get("path")))
            .collect();
        let number = items.len();
        (
            crate::media::dlna::didl_lite_items(&base_url, &items),
            number,
        )
    };
    let envelope = crate::media::dlna::browse_envelope(number, number, &didl);
    (
        [(header::CONTENT_TYPE, "text/xml; charset=utf-8")],
        envelope,
    )
        .into_response()
}

#[cfg(feature = "media")]
async fn dlna_scpd() -> Response {
    (
        [(header::CONTENT_TYPE, "text/xml; charset=utf-8")],
        crate::media::dlna::content_directory_scpd(),
    )
        .into_response()
}

#[cfg(feature = "media")]
async fn dlna_event() -> Response {
    let sid = format!("uuid:{}", uuid::Uuid::new_v4());
    (
        StatusCode::OK,
        [
            (header::HeaderName::from_static("sid"), sid),
            (
                header::HeaderName::from_static("timeout"),
                "Second-1800".to_string(),
            ),
        ],
        (),
    )
        .into_response()
}

#[cfg(feature = "media")]
async fn dlna_cm_scpd() -> Response {
    (
        [(header::CONTENT_TYPE, "text/xml; charset=utf-8")],
        crate::media::dlna::connection_manager_scpd(),
    )
        .into_response()
}

#[cfg(feature = "media")]
async fn dlna_cm_control(body: String) -> Response {
    if !body.contains("GetProtocolInfo") {
        return (StatusCode::INTERNAL_SERVER_ERROR, "unsupported action").into_response();
    }
    (
        [(header::CONTENT_TYPE, "text/xml; charset=utf-8")],
        crate::media::dlna::protocol_info_envelope(),
    )
        .into_response()
}

#[cfg(feature = "media")]
async fn dlna_cm_event() -> Response {
    StatusCode::OK.into_response()
}

async fn healthz() -> StatusCode {
    StatusCode::OK
}

async fn readyz(pool: SqlitePool) -> StatusCode {
    match sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(&pool)
        .await
    {
        Ok(_) => StatusCode::OK,
        Err(error) => {
            tracing::warn!(%error, "readiness check failed");
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

async fn request_id(request: Request, next: Next) -> Response {
    let id = request
        .headers()
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let mut response = next.run(request).await;
    if let Ok(value) = axum::http::HeaderValue::from_str(&id) {
        response.headers_mut().insert("x-request-id", value);
    }
    response
}

async fn static_handler(uri: axum::http::Uri, headers: axum::http::HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let Some(content) = Assets::get(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let etag = format!("\"{}\"", hex(&content.metadata.sha256_hash()));
    let fresh = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| etag_matches(value, &etag));
    // The UI is rebuilt with the server binary. `no-cache` makes the browser ask on
    // every load, and the ETag turns that ask into a 304 instead of a 13 MB download.
    let mut response = if fresh {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        (
            [(header::CONTENT_TYPE, mime_guess(path))],
            content.data.to_vec(),
        )
            .into_response()
    };
    let out = response.headers_mut();
    if let Ok(value) = header::HeaderValue::from_str(&etag) {
        out.insert(header::ETAG, value);
    }
    out.insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
    response
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// An `If-None-Match` value matches when one of its entries equals the ETag, or is `*`.
fn etag_matches(header: &str, etag: &str) -> bool {
    header.split(',').any(|candidate| {
        let candidate = candidate.trim();
        let candidate = candidate.strip_prefix("W/").unwrap_or(candidate);
        candidate == "*" || candidate == etag
    })
}

fn mime_guess(path: &str) -> &'static str {
    if path.ends_with(".wasm") {
        "application/wasm"
    } else if path.ends_with(".js") {
        "application/javascript"
    } else if path.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if path.ends_with(".css") {
        "text/css"
    } else {
        "application/octet-stream"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mount_serves_under_the_prefix_only() {
        use tower::ServiceExt;
        let app = mount(
            Router::new()
                .route("/healthz", get(healthz))
                .fallback(get(static_handler)),
            "/onerarrt",
        );
        let status = |path: &'static str| {
            let app = app.clone();
            async move {
                let response = app
                    .oneshot(Request::get(path).body(axum::body::Body::empty()).unwrap())
                    .await
                    .unwrap();
                let location = response
                    .headers()
                    .get(header::LOCATION)
                    .map(|v| v.to_str().unwrap().to_string());
                (response.status().as_u16(), location)
            }
        };
        assert_eq!(status("/onerarrt/healthz").await.0, 200);
        assert_eq!(status("/onerarrt/").await.0, 200);
        assert_eq!(
            status("/onerarrt?screen=library").await,
            (308, Some("/onerarrt/?screen=library".to_string()))
        );
        assert_eq!(status("/healthz").await.0, 404);
        assert_eq!(status("/onerarrtx/healthz").await.0, 404);
    }

    #[tokio::test]
    async fn static_assets_revalidate_with_an_etag() {
        use tower::ServiceExt;
        let app = Router::new().fallback(get(static_handler));
        let get = |path: &'static str, etag: Option<String>| {
            let app = app.clone();
            async move {
                let mut request = Request::get(path);
                if let Some(etag) = etag {
                    request = request.header(header::IF_NONE_MATCH, etag);
                }
                app.oneshot(request.body(axum::body::Body::empty()).unwrap())
                    .await
                    .unwrap()
            }
        };

        let response = get("/app.js", None).await;
        assert_eq!(response.status(), StatusCode::OK);
        let etag = response
            .headers()
            .get(header::ETAG)
            .expect("static asset carries an etag")
            .to_str()
            .unwrap()
            .to_string();
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-cache")
        );

        let cached = get("/app.js", Some(etag)).await;
        assert_eq!(cached.status(), StatusCode::NOT_MODIFIED);

        let stale = get("/app.js", Some("\"nope\"".to_string())).await;
        assert_eq!(stale.status(), StatusCode::OK);
    }

    #[test]
    fn an_etag_header_matches_weak_and_listed_values() {
        assert!(etag_matches("\"abc\"", "\"abc\""));
        assert!(etag_matches("W/\"abc\"", "\"abc\""));
        assert!(etag_matches("\"zzz\", \"abc\"", "\"abc\""));
        assert!(etag_matches("*", "\"abc\""));
        assert!(!etag_matches("\"abd\"", "\"abc\""));
    }

    #[tokio::test]
    async fn text_assets_are_compressed_and_media_is_not() {
        use tower::ServiceExt;
        let app = Router::new()
            .fallback(get(static_handler))
            .layer(compression());
        let response = app
            .clone()
            .oneshot(
                Request::get("/app.js")
                    .header(header::ACCEPT_ENCODING, "gzip")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let encoding = response
            .headers()
            .get(header::CONTENT_ENCODING)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        assert_eq!(encoding.as_deref(), Some("gzip"));

        let plain = app
            .oneshot(
                Request::get("/app.js")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            plain.headers().get(header::CONTENT_ENCODING).is_none(),
            "no accept-encoding means no compression"
        );
    }

    #[test]
    fn serves_wasm_mime() {
        assert_eq!(mime_guess("app_bg.wasm"), "application/wasm");
    }

    #[test]
    fn embedded_wasm_present() {
        assert!(
            Assets::get("app_bg.wasm").is_some(),
            "wasm bundle missing from embedded assets"
        );
    }

    #[test]
    fn metrics_register_expected_names() {
        let metrics = Metrics::new().expect("registry builds");
        metrics.inc_jobs();
        metrics.set_downloads_active(1);
        metrics.set_transcodes_active(1);
        metrics.record_request("GET", "/healthz", 200, 0.001);
        let text = metrics.render().expect("render succeeds");
        for name in [
            "jobs_total",
            "downloads_active",
            "transcodes_active",
            "api_requests_total",
            "api_latency_seconds",
        ] {
            assert!(text.contains(name), "missing {name}");
        }
    }
}

pub mod access;
pub mod notifications;

#[cfg(test)]
mod rate_limit_tests {
    use super::RateLimiter;
    use std::net::{IpAddr, Ipv4Addr};
    use std::time::Duration;

    #[test]
    fn allows_up_to_the_limit_then_blocks() {
        let limiter = RateLimiter::new(2, Duration::from_secs(60));
        let ip = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1));
        assert!(limiter.allow(ip));
        assert!(limiter.allow(ip));
        assert!(!limiter.allow(ip));
    }
}
