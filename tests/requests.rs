use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use onerarrt::api::{AppState, router_with_state};
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db::{self, SqlitePool};
use tempfile::TempDir;
use tower::ServiceExt;

async fn test_pool() -> (TempDir, SqlitePool) {
    let directory = TempDir::new().unwrap();
    let config = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: directory.path().join("requests.db"),
        },
        downloads: Downloads::default(),
        tmdb_api_key: None,
        completed_downloads: None,
    };
    db::migrate(&config).await.unwrap();
    let pool = db::connect(&config).await.unwrap();
    (directory, pool)
}

async fn app() -> (TempDir, SqlitePool, Router) {
    let (directory, pool) = test_pool().await;
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    (directory, pool, router_with_state(state))
}

async fn body_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn get(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

fn json_request(method: Method, uri: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn post_empty(uri: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .body(Body::empty())
        .unwrap()
}

fn delete(uri: &str) -> Request<Body> {
    Request::builder()
        .method(Method::DELETE)
        .uri(uri)
        .body(Body::empty())
        .unwrap()
}

async fn create(app: &Router, title: &str, year: i32, kind: &str) -> serde_json::Value {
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

async fn list(app: &Router) -> Vec<serde_json::Value> {
    let response = app.clone().oneshot(get("/api/v1/requests")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    body_json(response).await.as_array().unwrap().clone()
}

#[tokio::test]
async fn creates_and_lists_pending_requests() {
    let (_directory, _pool, app) = app().await;

    let created = create(&app, "Dune: Part Two", 2024, "movie").await;
    assert_eq!(created["title"], "Dune: Part Two");
    assert_eq!(created["year"], 2024);
    assert_eq!(created["kind"], "movie");
    assert_eq!(created["status"], "pending");
    assert_eq!(created["requested_by"], "anonymous");
    assert!(created["id"].as_i64().is_some());

    let rows = list(&app).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], created["id"]);
    assert_eq!(rows[0]["status"], "pending");
}

#[tokio::test]
async fn approves_a_request() {
    let (_directory, _pool, app) = app().await;
    let created = create(&app, "Severance", 2025, "series").await;
    let id = created["id"].as_i64().unwrap();

    let response = app
        .clone()
        .oneshot(post_empty(&format!("/api/v1/requests/{id}/approve")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["status"], "approved");
    assert_eq!(body["id"], id);

    let rows = list(&app).await;
    assert_eq!(rows[0]["status"], "approved");
}

#[tokio::test]
async fn declines_a_request() {
    let (_directory, _pool, app) = app().await;
    let created = create(&app, "Furiosa", 2024, "movie").await;
    let id = created["id"].as_i64().unwrap();

    let response = app
        .clone()
        .oneshot(post_empty(&format!("/api/v1/requests/{id}/decline")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["status"], "declined");

    let rows = list(&app).await;
    assert_eq!(rows[0]["status"], "declined");
}

#[tokio::test]
async fn deletes_a_request() {
    let (_directory, _pool, app) = app().await;
    let created = create(&app, "The Bear", 2024, "series").await;
    let id = created["id"].as_i64().unwrap();

    let response = app
        .clone()
        .oneshot(delete(&format!("/api/v1/requests/{id}")))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(list(&app).await.is_empty());

    let missing = app
        .oneshot(delete(&format!("/api/v1/requests/{id}")))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn rejects_invalid_bodies() {
    let (_directory, _pool, app) = app().await;

    let empty_title = app
        .clone()
        .oneshot(json_request(
            Method::POST,
            "/api/v1/requests",
            serde_json::json!({ "title": "   ", "year": 2024, "kind": "movie" }),
        ))
        .await
        .unwrap();
    assert_eq!(empty_title.status(), StatusCode::BAD_REQUEST);
    let body = body_json(empty_title).await;
    assert_eq!(body["error"], "request title is required");

    let bad_kind = app
        .clone()
        .oneshot(json_request(
            Method::POST,
            "/api/v1/requests",
            serde_json::json!({ "title": "Dune", "year": 2021, "kind": "book" }),
        ))
        .await
        .unwrap();
    assert_eq!(bad_kind.status(), StatusCode::BAD_REQUEST);
    let body = body_json(bad_kind).await;
    assert_eq!(body["error"], "request kind must be movie or series");

    let missing = app
        .clone()
        .oneshot(json_request(
            Method::POST,
            "/api/v1/requests",
            serde_json::json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::BAD_REQUEST);

    assert!(list(&app).await.is_empty());
}

#[tokio::test]
async fn missing_request_operations_return_not_found() {
    let (_directory, _pool, app) = app().await;

    let approve = app
        .clone()
        .oneshot(post_empty("/api/v1/requests/999/approve"))
        .await
        .unwrap();
    assert_eq!(approve.status(), StatusCode::NOT_FOUND);

    let decline = app
        .oneshot(post_empty("/api/v1/requests/999/decline"))
        .await
        .unwrap();
    assert_eq!(decline.status(), StatusCode::NOT_FOUND);
}
