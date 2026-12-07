//! Saving a download client keeps the stored password when the admin form
//! resends an empty one, so the UI never has to hold the secret.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use onerarrt::api::{AppState, load_download_clients};
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db;
use onerarrt::web::{self, Metrics};
use tempfile::TempDir;
use tower::ServiceExt;
use wiremock::matchers::{body_string_contains, header as has_header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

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

async fn save(app: &axum::Router, body: serde_json::Value) -> StatusCode {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/download-clients")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn empty_password_keeps_the_stored_one() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let app = web::router(state, pool.clone(), Metrics::new().unwrap());

    let first = serde_json::json!({
        "name": "main",
        "kind": "qbittorrent",
        "url": "http://127.0.0.1:1",
        "username": "admin",
        "password": "secret",
    });
    assert_eq!(save(&app, first).await, StatusCode::OK);

    // The UI resends the form without the password it never received.
    let second = serde_json::json!({
        "name": "main",
        "url": "http://127.0.0.1:1",
        "username": "admin",
        "password": "",
    });
    assert_eq!(save(&app, second).await, StatusCode::OK);

    let clients = load_download_clients(&pool).await.unwrap();
    let stored = clients
        .iter()
        .find(|c| c.name == "main")
        .expect("client persisted");
    assert_eq!(
        stored.password.as_deref(),
        Some("secret"),
        "an empty password keeps the stored one"
    );
}

#[tokio::test]
async fn test_endpoint_uses_stored_credentials_on_empty_body() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .and(body_string_contains("username=admin"))
        .and(body_string_contains("password=secret"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Set-Cookie", "SID=abc123; HttpOnly; path=/")
                .set_body_string("Ok."),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .and(has_header("Cookie", "SID=abc123"))
        .respond_with(ResponseTemplate::new(200).set_body_string("[]"))
        .expect(1)
        .mount(&server)
        .await;

    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let app = web::router(state, pool, Metrics::new().unwrap());

    let saved = serde_json::json!({
        "name": "main",
        "kind": "qbittorrent",
        "url": server.uri(),
        "username": "admin",
        "password": "secret",
    });
    assert_eq!(save(&app, saved).await, StatusCode::OK);

    // The test button resends the form with an empty password.
    let probe = serde_json::json!({
        "name": "main",
        "url": server.uri(),
        "username": "admin",
        "password": "",
    });
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/download-clients/test")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(probe.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}
