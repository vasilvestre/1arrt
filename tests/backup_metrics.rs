//! Backup/restore and Prometheus metrics integration tests.
#![cfg(feature = "media")]

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use onerarrt::api::AppState;
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db;
use onerarrt::web::{self, Metrics};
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
        url_base: String::new(),
        completed_downloads: None,
    }
}

async fn migrated_pool(cfg: &Config) -> db::SqlitePool {
    db::migrate(cfg).await.expect("migrations run");
    db::connect(cfg).await.expect("database connects")
}

async fn count_indexers(pool: &db::SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM indexers")
        .fetch_one(pool)
        .await
        .expect("count query")
}

#[tokio::test]
async fn backup_creates_file_and_restore_recovers_rows() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    let pool = migrated_pool(&cfg).await;

    sqlx::query("INSERT INTO indexers (name, kind, url) VALUES ('backup-test', 'torznab', 'http://example.test')")
        .execute(&pool)
        .await
        .expect("insert indexer");
    assert_eq!(count_indexers(&pool).await, 1);

    let out = dir.path().join("backups");
    let snapshot = db::backup(&cfg, &out).await.expect("backup succeeds");
    assert!(snapshot.is_file(), "backup file missing: {snapshot:?}");
    assert!(
        std::fs::metadata(&snapshot).unwrap().len() > 0,
        "backup file is empty"
    );

    sqlx::query("DELETE FROM indexers")
        .execute(&pool)
        .await
        .expect("delete indexers");
    pool.close().await;

    let safety = db::restore(&cfg, &snapshot)
        .await
        .expect("restore succeeds");
    let safety = safety.expect("current database was copied aside");
    assert!(safety.is_file(), "safety copy missing: {safety:?}");
    assert!(
        safety
            .file_name()
            .unwrap()
            .to_string_lossy()
            .contains(".bak-"),
        "unexpected safety copy name: {safety:?}"
    );

    let restored = db::connect(&cfg).await.expect("reconnect after restore");
    assert_eq!(count_indexers(&restored).await, 1);
    let name: String = sqlx::query_scalar("SELECT name FROM indexers LIMIT 1")
        .fetch_one(&restored)
        .await
        .expect("read restored row");
    assert_eq!(name, "backup-test");
}

#[tokio::test]
async fn restore_rejects_missing_backup() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    let missing = dir.path().join("nope.db");
    let error = db::restore(&cfg, &missing).await.unwrap_err();
    assert!(error.to_string().contains("backup file not found"));
}

#[tokio::test]
async fn metrics_and_readyz_are_served() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    let pool = migrated_pool(&cfg).await;

    let metrics = Metrics::new().expect("registry builds");
    metrics.inc_jobs();
    metrics.set_downloads_active(2);
    metrics.set_transcodes_active(1);

    let app = web::router(AppState::default(), pool, metrics);

    let health = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);

    let ready = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/readyz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        ready.status(),
        StatusCode::OK,
        "/readyz with a live database"
    );

    let response = app
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(
        content_type.starts_with("text/plain"),
        "unexpected content type: {content_type}"
    );

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();

    for name in [
        "jobs_total",
        "downloads_active",
        "transcodes_active",
        "api_requests_total",
        "api_latency_seconds",
    ] {
        assert!(text.contains(name), "missing metric {name} in:\n{text}");
    }
    assert!(text.contains("jobs_total 1"), "jobs_total not counted");
    assert!(
        text.contains("downloads_active 2"),
        "downloads gauge not set"
    );
    assert!(
        text.contains("transcodes_active 1"),
        "transcodes gauge not set"
    );
    assert!(
        text.contains("api_requests_total{"),
        "request middleware did not record anything"
    );
    assert!(
        text.contains(r#"path="/readyz""#),
        "readiness request was not recorded"
    );
}

#[tokio::test]
async fn capabilities_match_the_compiled_features() {
    let dir = TempDir::new().unwrap();
    let cfg = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: dir.path().join("onerarrt.db"),
        },
        downloads: Downloads::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&cfg).await.expect("migrations run");
    let pool = db::connect(&cfg).await.expect("database connects");
    let app = web::router(AppState::default(), pool, Metrics::new().unwrap());

    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/capabilities")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let caps = value.get("capabilities").expect("capabilities object");

    let expected = [
        ("media", cfg!(feature = "media")),
        ("arr", cfg!(feature = "arr")),
        ("platform", cfg!(feature = "platform")),
        ("rrffmpeg", cfg!(feature = "rrffmpeg")),
        ("webhooks_in", cfg!(feature = "webhooks_in")),
    ];
    for (name, compiled) in expected {
        assert_eq!(
            caps[name].as_bool(),
            Some(compiled),
            "capabilities.{name} must match the compiled feature"
        );
    }

    let enabled = value["enabled_features"]
        .as_array()
        .expect("enabled_features array");
    let listed = |name: &str| enabled.iter().any(|item| item.as_str() == Some(name));
    for (name, compiled) in expected {
        assert_eq!(
            listed(name),
            compiled,
            "enabled_features must list {name} only when it is compiled"
        );
    }
}

mod remote_access {

    use axum::Router;
    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::{Request, StatusCode, header};
    use onerarrt::api::AppState;
    use onerarrt::db;
    use onerarrt::web::{self, Metrics};
    use std::net::SocketAddr;
    use tempfile::TempDir;
    use tower::ServiceExt;

    async fn app() -> (Router, TempDir) {
        let dir = TempDir::new().unwrap();
        let cfg = super::test_config(&dir);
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
        let cfg = super::test_config(&dir);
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

    #[tokio::test]
    async fn base_url_and_remote_access_flag_round_trip() {
        let (app, _d) = app().await;
        let r = call(
            &app,
            "127.0.0.1",
            save(
                r#"{"listen":["127.0.0.1:8096"],"base_url":"/onerarrt/","enable_remote_access":true}"#,
            ),
        )
        .await;
        assert_eq!(r.status(), StatusCode::OK);
        let body = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();
        // Stored normalized (no trailing slash), same as config.toml's url_base.
        assert!(text.contains("\"base_url\":\"/onerarrt\""));
        assert!(text.contains("\"enable_remote_access\":true"));

        let r = call(&app, "127.0.0.1", get("/api/v1/settings/access")).await;
        let body = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();
        assert!(text.contains("\"base_url\":\"/onerarrt\""));
        assert!(text.contains("\"enable_remote_access\":true"));

        // Reset goes back to no override.
        let reset = Request::builder()
            .method("POST")
            .uri("/api/v1/settings/access/reset")
            .body(Body::empty())
            .unwrap();
        let r = call(&app, "127.0.0.1", reset).await;
        let body = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();
        assert!(text.contains("\"base_url\":\"\""));
        assert!(text.contains("\"enable_remote_access\":false"));
    }

    #[tokio::test]
    async fn trusted_proxies_setting_grants_forwarded_identity() {
        let (app, _d) = app().await;
        let r = call(
            &app,
            "127.0.0.1",
            save(
                r#"{"listen":["127.0.0.1:8096"],"allow_ips":["203.0.113.0/24","10.0.0.0/8"],"trusted_proxies":["203.0.113.5/32"]}"#,
            ),
        )
        .await;
        assert_eq!(r.status(), StatusCode::OK);
        let req = || {
            Request::builder()
                .uri("/healthz")
                .header("x-forwarded-user", "mallory")
                .header("x-forwarded-groups", "admin")
                .body(Body::empty())
                .unwrap()
        };
        // The configured trusted proxy's own forwarded identity is honoured.
        assert!(
            call(&app, "203.0.113.5", req())
                .await
                .headers()
                .contains_key("x-onerarrt-user"),
            "a request whose peer matches trusted_proxies must have its identity headers believed"
        );
        // A different, non-trusted peer cannot forge the same header.
        assert!(
            !call(&app, "10.0.0.9", req())
                .await
                .headers()
                .contains_key("x-onerarrt-user"),
            "a peer outside trusted_proxies must not have its identity headers believed"
        );
    }
}
