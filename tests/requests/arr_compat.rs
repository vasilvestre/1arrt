use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use tower::ServiceExt;

use crate::support::*;

#[tokio::test]
async fn arr_v3_compat_surface() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime, monitor_mode) VALUES ('mv1','Movie','Compat Movie',2024,'/tmp/missing.mp4',10,'2026-01-01T00:00:00Z','all')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let res = app.clone().oneshot(get("/api/v3/movie")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body[0]["title"], "Compat Movie");
    assert_eq!(body[0]["hasFile"], false);

    let res = app
        .clone()
        .oneshot(get("/api/v3/wanted/missing"))
        .await
        .unwrap();
    assert_eq!(body_json(res).await[0]["id"], "mv1");

    let res = app.oneshot(get("/api/v3/system/status")).await.unwrap();
    assert_eq!(body_json(res).await["appName"], "onerarrt");
}

#[tokio::test]
async fn arr_v3_command_and_queue_surface() {
    let (_dir, _pool, app) = app().await;
    let cmd = Request::builder()
        .method(Method::POST)
        .uri("/api/v3/command")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"name":"TestCommand"}"#))
        .unwrap();
    let res = app.clone().oneshot(cmd).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let id = body_json(res).await["id"].as_i64().unwrap();

    let res = app
        .clone()
        .oneshot(get(&format!("/api/v3/command/{id}")))
        .await
        .unwrap();
    assert_eq!(body_json(res).await["status"], "completed");

    let res = app.clone().oneshot(get("/api/v3/command")).await.unwrap();
    assert_eq!(body_json(res).await[0]["name"], "TestCommand");

    let res = app.oneshot(get("/api/v3/queue")).await.unwrap();
    assert!(body_json(res).await["records"].is_array());
}

#[tokio::test]
async fn arr_v3_config_surface() {
    let (_dir, _pool, app) = app().await;
    let add = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/indexers")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"name":"demo","kind":"torznab","url":"http://localhost:9117"}"#,
        ))
        .unwrap();
    app.clone().oneshot(add).await.unwrap();

    let res = app.clone().oneshot(get("/api/v3/indexer")).await.unwrap();
    assert_eq!(body_json(res).await[0]["name"], "demo");

    let res = app
        .clone()
        .oneshot(get("/api/v3/qualityprofile"))
        .await
        .unwrap();
    assert!(!body_json(res).await.as_array().unwrap().is_empty());

    let res = app.oneshot(get("/api/v3/rootfolder")).await.unwrap();
    assert!(body_json(res).await.is_array());
}

#[tokio::test]
async fn arr_v3_tags_and_download_clients() {
    let (_dir, _pool, app) = app().await;
    let tag = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/tags")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"name":"anime"}"#))
        .unwrap();
    app.clone().oneshot(tag).await.unwrap();
    let client = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/download-clients")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"name":"qbit","kind":"qbittorrent","url":"http://127.0.0.1:1"}"#,
        ))
        .unwrap();
    app.clone().oneshot(client).await.unwrap();

    let res = app.clone().oneshot(get("/api/v3/tag")).await.unwrap();
    assert_eq!(body_json(res).await[0]["label"], "anime");

    let res = app.oneshot(get("/api/v3/downloadclient")).await.unwrap();
    assert_eq!(body_json(res).await[0]["name"], "qbit");
}
