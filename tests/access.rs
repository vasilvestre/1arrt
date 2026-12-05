//! Remote access: IP allow-list, basic auth, validation, forged identity headers.

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use onerarrt::api::AppState;
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db;
use onerarrt::web::{self, Metrics};
use std::net::SocketAddr;
use tempfile::TempDir;
use tower::ServiceExt;

fn test_config(dir: &TempDir) -> Config {
    Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: dir.path().join("onerarrt.db"),
        },
        downloads: Downloads::default(),
        tmdb_api_key: None,
        access: None,
        completed_downloads: None,
    }
}

async fn app() -> (Router, TempDir) {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    let router = web::router(AppState::default(), pool, Metrics::new().unwrap());
    (router, dir)
}

async fn call(app: &Router, from: &str, mut req: Request<Body>) -> axum::response::Response {
    let addr: SocketAddr = format!("{from}:5000").parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(addr));
    app.clone().oneshot(req).await.unwrap()
}

fn get(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

fn save(json: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/api/v1/settings/access")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json.to_string()))
        .unwrap()
}

#[tokio::test]
async fn unprotected_non_local_listen_is_rejected() {
    let (app, _d) = app().await;
    let r = call(&app, "127.0.0.1", save(r#"{"listen":["0.0.0.0:8096"]}"#)).await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn allow_list_filters_remote_but_never_loopback() {
    let (app, _d) = app().await;
    let r = call(
        &app,
        "127.0.0.1",
        save(r#"{"listen":["127.0.0.1:8096"],"allow_ips":["192.168.1.0/24"]}"#),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(
        call(&app, "192.168.1.9", get("/healthz")).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        call(&app, "8.8.8.8", get("/healthz")).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&app, "127.0.0.1", get("/healthz")).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn basic_auth_guards_ui_and_api_not_probes_or_jellyfin() {
    let (app, _d) = app().await;
    let r = call(
        &app,
        "127.0.0.1",
        save(r#"{"listen":["127.0.0.1:8096"],"basic_user":"me","basic_password":"s3cret"}"#),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    let body = axum::body::to_bytes(r.into_body(), usize::MAX)
        .await
        .unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    assert!(text.contains("\"basic_password_set\":true"));
    assert!(!text.contains("argon2"), "hash must never be returned");

    let r = call(&app, "10.0.0.5", get("/api/v1/version")).await;
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    assert!(r.headers().contains_key(header::WWW_AUTHENTICATE));
    assert_eq!(
        call(&app, "10.0.0.5", get("/healthz")).await.status(),
        StatusCode::OK
    );
    assert_ne!(
        call(&app, "10.0.0.5", get("/System/Info")).await.status(),
        StatusCode::UNAUTHORIZED
    );

    // "me:s3cret"
    let ok = Request::builder()
        .uri("/api/v1/version")
        .header(header::AUTHORIZATION, "Basic bWU6czNjcmV0")
        .body(Body::empty())
        .unwrap();
    assert_eq!(call(&app, "10.0.0.5", ok).await.status(), StatusCode::OK);
    let bad = Request::builder()
        .uri("/api/v1/version")
        .header(header::AUTHORIZATION, "Basic bWU6d3Jvbmc=")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        call(&app, "10.0.0.5", bad).await.status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn forwarded_identity_only_from_trusted_proxy() {
    let (app, _d) = app().await;
    let req = || {
        Request::builder()
            .uri("/healthz")
            .header("x-forwarded-user", "mallory")
            .header("x-forwarded-groups", "admin")
            .body(Body::empty())
            .unwrap()
    };
    // Loopback peer is a proxy: identity is honoured.
    assert!(
        call(&app, "127.0.0.1", req())
            .await
            .headers()
            .contains_key("x-onerarrt-user")
    );
    // A remote peer cannot forge it.
    assert!(
        !call(&app, "10.0.0.5", req())
            .await
            .headers()
            .contains_key("x-onerarrt-user")
    );
}

#[tokio::test]
async fn reset_returns_to_the_seed() {
    let (app, _d) = app().await;
    call(
        &app,
        "127.0.0.1",
        save(r#"{"listen":["127.0.0.1:8096"],"allow_ips":["192.168.1.0/24"]}"#),
    )
    .await;
    let reset = Request::builder()
        .method("POST")
        .uri("/api/v1/settings/access/reset")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        call(&app, "127.0.0.1", reset).await.status(),
        StatusCode::OK
    );
    assert_eq!(
        call(&app, "8.8.8.8", get("/healthz")).await.status(),
        StatusCode::OK
    );
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn status(port: u16) -> Option<u16> {
    let url = format!("http://127.0.0.1:{port}/healthz");
    reqwest::get(url).await.ok().map(|r| r.status().as_u16())
}

#[tokio::test]
async fn changing_listen_addresses_rebinds_live_and_keeps_old_ones_on_failure() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    let (first, second) = (free_port(), free_port());
    let mut seed = cfg.clone();
    seed.bind = format!("127.0.0.1:{first}");
    let access = web::access::Access::load(pool.clone(), &seed).await;
    let app = web::router_with_access(
        AppState::default(),
        pool,
        Metrics::new().unwrap(),
        access.clone(),
    );
    access.start(app.clone()).await.unwrap();
    assert_eq!(status(first).await, Some(200));

    let body = |port: u16| format!(r#"{{"listen":["127.0.0.1:{port}"]}}"#);
    let r = call(&app, "127.0.0.1", save(&body(second))).await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(status(second).await, Some(200));
    assert_eq!(
        status(first).await,
        None,
        "dropped address must stop answering"
    );

    // A bind that fails leaves the current listener untouched.
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let busy = taken.local_addr().unwrap().port();
    let r = call(&app, "127.0.0.1", save(&body(busy))).await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    assert_eq!(status(second).await, Some(200));
}
