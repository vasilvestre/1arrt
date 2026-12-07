use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use onerarrt::api::{AppState, router_with_state};
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db::{self, SqlitePool};
use tempfile::TempDir;
use tower::ServiceExt;

pub(crate) async fn test_pool() -> (TempDir, SqlitePool) {
    let directory = TempDir::new().unwrap();
    let config = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: directory.path().join("requests.db"),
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

pub(crate) async fn app() -> (TempDir, SqlitePool, Router) {
    let (directory, pool) = test_pool().await;
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    (directory, pool, router_with_state(state))
}

pub(crate) async fn body_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

pub(crate) fn get(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

pub(crate) fn json_request(method: Method, uri: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

pub(crate) fn post_empty(uri: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .body(Body::empty())
        .unwrap()
}

pub(crate) fn delete(uri: &str) -> Request<Body> {
    Request::builder()
        .method(Method::DELETE)
        .uri(uri)
        .body(Body::empty())
        .unwrap()
}

pub(crate) async fn create(app: &Router, title: &str, year: i32, kind: &str) -> serde_json::Value {
    let response = app
        .clone()
        .oneshot(json_request(
            Method::POST,
            "/api/v1/requests",
            serde_json::json!({ "title": title, "year": year, "kind": kind }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    body_json(response).await
}

pub(crate) async fn list(app: &Router) -> Vec<serde_json::Value> {
    let response = app.clone().oneshot(get("/api/v1/requests")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    body_json(response).await.as_array().unwrap().clone()
}
