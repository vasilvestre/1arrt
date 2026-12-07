#![cfg(feature = "arr")]

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use onerarrt::api::{AppState, router_with_state};
use onerarrt::auth::CurrentUser;
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db;
use tempfile::TempDir;
use tower::ServiceExt;

async fn app() -> (TempDir, Router) {
    let directory = TempDir::new().unwrap();
    let config = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: directory.path().join("settings-admin.db"),
        },
        downloads: Downloads::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&config).await.unwrap();
    let pool = db::connect(&config).await.unwrap();
    let state = AppState::from_pool(pool).await.unwrap();
    (directory, router_with_state(state))
}

fn caller(role: &str) -> CurrentUser {
    CurrentUser {
        id: None,
        name: format!("key-{role}"),
        role: role.to_string(),
    }
}

fn with_role(mut request: Request<Body>, role: &str) -> Request<Body> {
    request.extensions_mut().insert(caller(role));
    request
}

fn save_general() -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/api/v1/settings/general")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"server_name":"test"}"#))
        .unwrap()
}

#[tokio::test]
async fn a_user_key_cannot_write_settings() {
    let (_directory, app) = app().await;
    let response = app
        .oneshot(with_role(save_general(), "user"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_admin_key_can_write_settings() {
    let (_directory, app) = app().await;
    let response = app
        .oneshot(with_role(save_general(), "admin"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn whoami_reports_the_caller() {
    let (_directory, app) = app().await;
    let request = Request::builder()
        .uri("/api/v1/whoami")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(with_role(request, "admin")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["name"], "key-admin");
    assert_eq!(body["role"], "admin");
    assert_eq!(body["authenticated"], true);
}
