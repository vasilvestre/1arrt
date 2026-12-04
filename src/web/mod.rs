use crate::config::Config;
use crate::features;
use axum::{
    Router,
    extract::{MatchedPath, Request, State},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use prometheus::{
    Encoder, HistogramOpts, HistogramVec, IntCounter, IntCounterVec, IntGauge, Registry,
    TextEncoder,
};
use rust_embed::RustEmbed;
use sqlx::SqlitePool;
use std::net::SocketAddr;
use std::time::Instant;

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

/// Build the HTTP router. `pool` backs the readiness probe; `metrics` backs
/// `GET /metrics` and the request middleware.
pub fn router(state: crate::api::AppState, pool: SqlitePool, metrics: Metrics) -> Router {
    let readiness_pool = pool;
    let metrics_state = metrics.clone();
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
        .merge(crate::api::router_with_state(state));
    #[cfg(feature = "platform")]
    if features::enabled("platform") {
        app = app.merge(crate::jellyfin::router());
    }
    app.fallback(get(static_handler))
        .layer(middleware::from_fn(request_id))
        .layer(middleware::from_fn_with_state(metrics, track_metrics))
}

pub async fn serve(cfg: Config) -> anyhow::Result<()> {
    let pool = crate::db::connect(&cfg)
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let state = crate::api::AppState::from_pool_with_config(pool.clone(), &cfg)
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let metrics = Metrics::new().map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let app = router(state, pool, metrics);
    let addr: SocketAddr = cfg.bind.parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("listening on {}", addr);
    axum::serve(listener, app).await?;
    Ok(())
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

async fn static_handler(uri: axum::http::Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    match Assets::get(path) {
        Some(content) => {
            let mime = mime_guess(path);
            ([(header::CONTENT_TYPE, mime)], content.data.to_vec()).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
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
