//! Granular per-user permissions (parity gap 14): `allow_delete_media` and
//! `allow_download`, layered on the binary `users.role` split.
#![cfg(feature = "media")]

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
        url_base: String::new(),
        completed_downloads: None,
    }
}

async fn app() -> (Router, db::SqlitePool, TempDir) {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let router = web::router(state, pool.clone(), Metrics::new().unwrap());
    (router, pool, dir)
}

/// Send a request from `from` (a loopback peer is a trusted proxy, so
/// forwarded identity headers are honoured).
async fn call(app: &Router, from: &str, mut req: Request<Body>) -> axum::response::Response {
    let addr: SocketAddr = format!("{from}:5000").parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(addr));
    app.clone().oneshot(req).await.unwrap()
}

fn get(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

fn delete(uri: &str) -> Request<Body> {
    Request::builder()
        .method("DELETE")
        .uri(uri)
        .body(Body::empty())
        .unwrap()
}

fn post_json(uri: &str, json: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json.to_string()))
        .unwrap()
}

/// A request carrying a forwarded identity, as a trusted proxy would send.
fn as_user(uri: &str, method: &str, user: &str, groups: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("x-forwarded-user", user)
        .header("x-forwarded-groups", groups)
        .body(Body::empty())
        .unwrap()
}

async fn insert_item(pool: &db::SqlitePool, id: &str) {
    let path = format!("/nonexistent/{id}.mkv");
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, path, size, mtime) VALUES (?, 'movie', 'Test', ?, 0, '2020-01-01')",
    )
    .bind(id)
    .bind(path)
    .execute(pool)
    .await
    .expect("insert item");
}

async fn user_id(pool: &db::SqlitePool, name: &str) -> String {
    sqlx::query_scalar("SELECT id FROM users WHERE name = ?")
        .bind(name)
        .fetch_one(pool)
        .await
        .expect("user row exists")
}

#[tokio::test]
async fn permissions_round_trip() {
    let (app, _pool, _d) = app().await;
    let r = call(
        &app,
        "127.0.0.1",
        post_json(
            "/api/v1/users/alice/permissions",
            r#"{"allow_delete_media":true,"allow_download":false}"#,
        ),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);

    let r = call(&app, "127.0.0.1", get("/api/v1/users/alice/permissions")).await;
    assert_eq!(r.status(), StatusCode::OK);
    let body = axum::body::to_bytes(r.into_body(), usize::MAX)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["allow_delete_media"], true);
    assert_eq!(v["allow_download"], false);
}

#[tokio::test]
async fn defaults_follow_the_role() {
    let (app, _pool, _d) = app().await;
    // An unknown user is treated as a regular user: restrictive defaults.
    let r = call(&app, "127.0.0.1", get("/api/v1/users/ghost/permissions")).await;
    let body = axum::body::to_bytes(r.into_body(), usize::MAX)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["role"], "user", "unknown user defaults to regular user");
    assert_eq!(v["allow_delete_media"], false);
    assert_eq!(v["allow_download"], false);
}

#[tokio::test]
async fn regular_user_is_denied_by_default() {
    let (app, pool, _d) = app().await;
    insert_item(&pool, "item-1").await;

    let r = call(
        &app,
        "127.0.0.1",
        as_user("/api/v1/items/item-1", "DELETE", "bob", ""),
    )
    .await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN);

    let r = call(
        &app,
        "127.0.0.1",
        as_user("/api/v1/items/item-1/download", "GET", "bob", ""),
    )
    .await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn admin_is_allowed() {
    let (app, pool, _d) = app().await;
    insert_item(&pool, "item-2").await;

    let r = call(
        &app,
        "127.0.0.1",
        as_user("/api/v1/items/item-2", "DELETE", "root", "admin"),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
}

#[tokio::test]
async fn flags_grant_a_regular_user() {
    let (app, pool, _d) = app().await;
    insert_item(&pool, "item-3").await;

    // Resolve bob's identity once so the users row exists.
    call(
        &app,
        "127.0.0.1",
        as_user("/api/v1/version", "GET", "bob", ""),
    )
    .await;
    let id = user_id(&pool, "bob").await;

    let r = call(
        &app,
        "127.0.0.1",
        post_json(
            &format!("/api/v1/users/{id}/permissions"),
            r#"{"allow_delete_media":true,"allow_download":true}"#,
        ),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);

    let r = call(
        &app,
        "127.0.0.1",
        as_user("/api/v1/items/item-3", "DELETE", "bob", ""),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
}

#[tokio::test]
async fn no_identity_stays_permissive() {
    let (app, pool, _d) = app().await;
    insert_item(&pool, "item-4").await;

    // No forwarded identity, no auth required: local install, unchanged.
    let r = call(&app, "127.0.0.1", delete("/api/v1/items/item-4")).await;
    assert_eq!(r.status(), StatusCode::OK);
}

#[tokio::test]
async fn empty_quality_cap_clears_it() {
    let (app, _pool, _d) = app().await;

    let r = call(
        &app,
        "127.0.0.1",
        post_json(
            "/api/v1/users/alice/settings",
            r#"{"max_quality_profile_id":"hd-1080p"}"#,
        ),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);

    // An explicit empty string clears the cap; an absent key would keep it.
    let r = call(
        &app,
        "127.0.0.1",
        post_json(
            "/api/v1/users/alice/settings",
            r#"{"max_quality_profile_id":""}"#,
        ),
    )
    .await;
    assert_eq!(r.status(), StatusCode::OK);
    let body = axum::body::to_bytes(r.into_body(), usize::MAX)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(
        v["max_quality_profile_id"].is_null(),
        "empty string clears the cap: {v}"
    );

    // With no cap, alice may target a profile above the old limit.
    let r = call(
        &app,
        "127.0.0.1",
        post_json(
            "/api/v1/request",
            r#"{"title":"Dune","kind":"movie","requestedBy":"alice","qualityProfileId":"uhd-2160p"}"#,
        ),
    )
    .await;
    let status = r.status();
    let body = axum::body::to_bytes(r.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&body)
    );
}
