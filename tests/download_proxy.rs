#![cfg(feature = "arr")]
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use onerarrt::api::{AppState, router_with_state};
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db::{self, SqlitePool};
use tempfile::TempDir;
use tower::ServiceExt;
use wiremock::matchers::{body_string, header as wm_header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn test_pool() -> (TempDir, SqlitePool) {
    let directory = TempDir::new().unwrap();
    let config = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: directory.path().join("download-proxy.db"),
        },
        downloads: Downloads::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&config).await.unwrap();
    let pool = db::connect(&config).await.unwrap();
    (directory, pool)
}

/// Build the router after the rows exist, so `AppState` loads them.
async fn app_with(pool: SqlitePool) -> Router {
    let state = AppState::from_pool(pool).await.unwrap();
    router_with_state(state)
}

/// Insert a download client row directly and return its id and proxy token.
async fn seed_client(pool: &SqlitePool, name: &str, url: &str, token: &str) -> i64 {
    sqlx::query(
        "INSERT INTO download_clients (kind, name, url, username, password, proxy_token) VALUES ('qbittorrent', ?, ?, 'admin', 'secret', ?)",
    )
    .bind(name)
    .bind(url)
    .bind(token)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query_scalar("SELECT id FROM download_clients WHERE name = ?")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn login_mock() -> Mock {
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Set-Cookie", "SID=abc123; HttpOnly; path=/")
                .set_body_string("Ok."),
        )
}

async fn body_bytes(response: axum::response::Response) -> Vec<u8> {
    to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec()
}

#[tokio::test]
async fn valid_token_forwards_get() {
    let (_dir, pool) = test_pool().await;
    let server = MockServer::start().await;
    login_mock().mount(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/v2/app/version"))
        .and(wm_header("Cookie", "SID=abc123"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "text/plain")
                .set_body_string("v5.0.0"),
        )
        .expect(1)
        .mount(&server)
        .await;
    let id = seed_client(&pool, "qbit", &server.uri(), "dct_good").await;
    let app = app_with(pool.clone()).await;

    let request = Request::builder()
        .uri(format!(
            "/api/v1/download-clients/{id}/proxy/api/v2/app/version"
        ))
        .header("x-proxy-token", "dct_good")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        "text/plain"
    );
    assert_eq!(body_bytes(response).await, b"v5.0.0");
}

#[tokio::test]
async fn valid_token_forwards_post_body() {
    let (_dir, pool) = test_pool().await;
    let server = MockServer::start().await;
    login_mock().mount(&server).await;
    Mock::given(method("POST"))
        .and(path("/api/v2/torrents/add"))
        .and(wm_header("Cookie", "SID=abc123"))
        .and(body_string("urls=magnet%3A%3Fxt%3Dabc"))
        .respond_with(ResponseTemplate::new(200).set_body_string("Ok."))
        .expect(1)
        .mount(&server)
        .await;
    let id = seed_client(&pool, "qbit", &server.uri(), "dct_good").await;
    let app = app_with(pool.clone()).await;

    let request = Request::builder()
        .method(Method::POST)
        .uri(format!(
            "/api/v1/download-clients/{id}/proxy/api/v2/torrents/add"
        ))
        .header("x-proxy-token", "dct_good")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("urls=magnet%3A%3Fxt%3Dabc"))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_bytes(response).await, b"Ok.");
}

#[tokio::test]
async fn upstream_status_is_preserved() {
    let (_dir, pool) = test_pool().await;
    let server = MockServer::start().await;
    login_mock().mount(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(409).set_body_string("conflict"))
        .mount(&server)
        .await;
    let id = seed_client(&pool, "qbit", &server.uri(), "dct_good").await;
    let app = app_with(pool.clone()).await;

    let request = Request::builder()
        .uri(format!(
            "/api/v1/download-clients/{id}/proxy/api/v2/torrents/info"
        ))
        .header("x-proxy-token", "dct_good")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(body_bytes(response).await, b"conflict");
}

#[tokio::test]
async fn token_in_query_is_accepted() {
    let (_dir, pool) = test_pool().await;
    let server = MockServer::start().await;
    login_mock().mount(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/v2/app/version"))
        .respond_with(ResponseTemplate::new(200).set_body_string("v5"))
        .mount(&server)
        .await;
    let id = seed_client(&pool, "qbit", &server.uri(), "dct_good").await;
    let app = app_with(pool.clone()).await;

    let request = Request::builder()
        .uri(format!(
            "/api/v1/download-clients/{id}/proxy/api/v2/app/version?token=dct_good"
        ))
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn missing_token_is_unauthorized() {
    let (_dir, pool) = test_pool().await;
    let id = seed_client(&pool, "qbit", "http://127.0.0.1:1", "dct_good").await;
    let app = app_with(pool.clone()).await;

    let request = Request::builder()
        .uri(format!(
            "/api/v1/download-clients/{id}/proxy/api/v2/app/version"
        ))
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn invalid_token_is_unauthorized() {
    let (_dir, pool) = test_pool().await;
    let id = seed_client(&pool, "qbit", "http://127.0.0.1:1", "dct_good").await;
    let app = app_with(pool.clone()).await;

    let request = Request::builder()
        .uri(format!(
            "/api/v1/download-clients/{id}/proxy/api/v2/app/version"
        ))
        .header("x-proxy-token", "dct_wrong")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn unknown_id_is_not_found() {
    let (_dir, pool) = test_pool().await;
    let app = app_with(pool).await;

    let request = Request::builder()
        .uri("/api/v1/download-clients/9999/proxy/api/v2/app/version")
        .header("x-proxy-token", "dct_good")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn token_of_another_client_is_unauthorized() {
    let (_dir, pool) = test_pool().await;
    let first = seed_client(&pool, "first", "http://127.0.0.1:1", "dct_first").await;
    seed_client(&pool, "second", "http://127.0.0.1:1", "dct_second").await;
    let app = app_with(pool.clone()).await;

    let request = Request::builder()
        .uri(format!(
            "/api/v1/download-clients/{first}/proxy/api/v2/app/version"
        ))
        .header("x-proxy-token", "dct_second")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn directory_traversal_is_rejected() {
    let (_dir, pool) = test_pool().await;
    let id = seed_client(&pool, "qbit", "http://127.0.0.1:1", "dct_good").await;
    let app = app_with(pool.clone()).await;

    let request = Request::builder()
        .uri(format!(
            "/api/v1/download-clients/{id}/proxy/api/v2/../../etc/passwd"
        ))
        .header("x-proxy-token", "dct_good")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}
