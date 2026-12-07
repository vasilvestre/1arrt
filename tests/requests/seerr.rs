use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use tower::ServiceExt;

use crate::support::*;

#[tokio::test]
async fn seerr_compat_request_surface() {
    let (_dir, _pool, app) = app().await;
    let create = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/request")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"title":"Seerr Movie","year":2024,"mediaType":"movie","requestedBy":"dave"}"#,
        ))
        .unwrap();
    let res = app.clone().oneshot(create).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let id = body_json(res).await["id"].as_i64().unwrap();

    let res = app.clone().oneshot(get("/api/v1/request")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body["results"][0]["media"]["title"], "Seerr Movie");
    assert_eq!(body["results"][0]["status"], 1);

    let res = app
        .clone()
        .oneshot(get(&format!("/api/v1/request/{id}")))
        .await
        .unwrap();
    assert_eq!(body_json(res).await["requestedBy"]["displayName"], "dave");

    let res = app.oneshot(get("/api/v1/request/count")).await.unwrap();
    assert_eq!(body_json(res).await["pending"], 1);
}

#[tokio::test]
async fn seerr_approve_and_decline() {
    let (_dir, _pool, app) = app().await;
    let create = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/request")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"title":"Approve Me","mediaType":"movie"}"#))
        .unwrap();
    let id = body_json(app.clone().oneshot(create).await.unwrap()).await["id"]
        .as_i64()
        .unwrap();

    let approve = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/request/{id}/approve"))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(approve).await.unwrap();
    assert_eq!(body_json(res).await["status"], 2);

    let decline = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/request/{id}/decline"))
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(decline).await.unwrap();
    assert_eq!(body_json(res).await["status"], 3);
}

#[tokio::test]
async fn seerr_issue_and_comments() {
    let (_dir, _pool, app) = app().await;
    let create = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/issue")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"title":"Playback broken","message":"no audio"}"#,
        ))
        .unwrap();
    let res = app.clone().oneshot(create).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let id = body_json(res).await["id"].as_i64().unwrap();

    let comment = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/issue/{id}/comment"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"message":"investigating","created_by":"admin"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(comment).await.unwrap().status(),
        StatusCode::CREATED
    );

    let res = app
        .clone()
        .oneshot(get(&format!("/api/v1/issue/{id}/comments")))
        .await
        .unwrap();
    let comments = body_json(res).await;
    assert_eq!(comments[0]["message"], "investigating");

    let res = app.oneshot(get("/api/v1/issue")).await.unwrap();
    assert_eq!(body_json(res).await["results"][0]["comments"], 1);
}

#[tokio::test]
async fn seerr_media_and_user_requests() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('sm1','Movie','Seerr Media',2024,'/tmp/sm1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let create = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/request")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"title":"Media Request","requestedBy":"dave"}"#,
        ))
        .unwrap();
    app.clone().oneshot(create).await.unwrap();

    let res = app.clone().oneshot(get("/api/v1/media")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body["results"][0]["title"], "Seerr Media");
    assert_eq!(body["results"][0]["status"], 3);

    let res = app
        .oneshot(get("/api/v1/user/dave/requests"))
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body["results"][0]["title"], "Media Request");
}
