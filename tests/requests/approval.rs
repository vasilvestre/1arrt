use axum::Router;
use axum::http::{Method, StatusCode};
use tower::ServiceExt;

use crate::support::*;

async fn set_user_settings(app: &Router, user: &str, body: serde_json::Value) {
    let res = app
        .clone()
        .oneshot(json_request(
            Method::POST,
            &format!("/api/v1/users/{user}/settings"),
            body,
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

async fn seerr_create(app: &Router, body: serde_json::Value) -> axum::response::Response {
    app.clone()
        .oneshot(json_request(Method::POST, "/api/v1/request", body))
        .await
        .unwrap()
}

#[tokio::test]
async fn request_4k_denied_without_permission() {
    let (_dir, _pool, app) = app().await;
    set_user_settings(
        &app,
        "alice",
        serde_json::json!({ "can_request_4k": false }),
    )
    .await;

    let res = seerr_create(
        &app,
        serde_json::json!({ "title": "Dune", "kind": "movie", "requestedBy": "alice", "is4k": true }),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    set_user_settings(&app, "alice", serde_json::json!({ "can_request_4k": true })).await;
    let res = seerr_create(
        &app,
        serde_json::json!({ "title": "Dune", "kind": "movie", "requestedBy": "alice", "is4k": true }),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn request_denied_without_can_request() {
    let (_dir, _pool, app) = app().await;
    set_user_settings(&app, "bob", serde_json::json!({ "can_request": false })).await;

    let res = seerr_create(
        &app,
        serde_json::json!({ "title": "Alien", "kind": "movie", "requestedBy": "bob" }),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn request_denied_above_quality_cap() {
    let (_dir, _pool, app) = app().await;
    set_user_settings(
        &app,
        "carol",
        serde_json::json!({ "max_quality_profile_id": "hd-1080p" }),
    )
    .await;

    let res = seerr_create(
        &app,
        serde_json::json!({
            "title": "Dune", "kind": "movie", "requestedBy": "carol",
            "qualityProfileId": "uhd-2160p"
        }),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let res = seerr_create(
        &app,
        serde_json::json!({
            "title": "Dune", "kind": "movie", "requestedBy": "carol",
            "qualityProfileId": "hd-1080p"
        }),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn auto_approve_settings_round_trip_and_apply() {
    let (_dir, _pool, app) = app().await;

    let res = app
        .clone()
        .oneshot(get("/api/v1/settings/requests"))
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body["auto_approve"], false);
    assert_eq!(body["auto_approve_4k"], false);

    let res = app
        .clone()
        .oneshot(json_request(
            Method::POST,
            "/api/v1/settings/requests",
            serde_json::json!({ "auto_approve": true, "auto_approve_4k": false }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .clone()
        .oneshot(get("/api/v1/settings/requests"))
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body["auto_approve"], true);
    assert_eq!(body["auto_approve_4k"], false);

    // Non-4K request is auto-approved.
    let res = seerr_create(
        &app,
        serde_json::json!({ "title": "Dune", "kind": "movie", "requestedBy": "dave" }),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let id = body_json(res).await["id"].as_i64().unwrap();
    let res = app
        .clone()
        .oneshot(get(&format!("/api/v1/request/{id}")))
        .await
        .unwrap();
    assert_eq!(body_json(res).await["rawStatus"], "approved");

    // 4K request stays pending because auto_approve_4k is off.
    set_user_settings(&app, "dave", serde_json::json!({ "can_request_4k": true })).await;
    let res = seerr_create(
        &app,
        serde_json::json!({ "title": "Dune 4K", "kind": "movie", "requestedBy": "dave", "is4k": true }),
    )
    .await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let id = body_json(res).await["id"].as_i64().unwrap();
    let res = app
        .clone()
        .oneshot(get(&format!("/api/v1/request/{id}")))
        .await
        .unwrap();
    assert_eq!(body_json(res).await["rawStatus"], "pending");

    // Turn on 4K auto-approval: 4K request is now approved.
    app.clone()
        .oneshot(json_request(
            Method::POST,
            "/api/v1/settings/requests",
            serde_json::json!({ "auto_approve": true, "auto_approve_4k": true }),
        ))
        .await
        .unwrap();
    let res = seerr_create(
        &app,
        serde_json::json!({ "title": "Dune 4K again", "kind": "movie", "requestedBy": "dave", "is4k": true }),
    )
    .await;
    let id = body_json(res).await["id"].as_i64().unwrap();
    let res = app
        .oneshot(get(&format!("/api/v1/request/{id}")))
        .await
        .unwrap();
    assert_eq!(body_json(res).await["rawStatus"], "approved");
}

#[tokio::test]
async fn user_settings_expose_request_permissions() {
    let (_dir, _pool, app) = app().await;
    let res = app
        .clone()
        .oneshot(get("/api/v1/users/erin/settings"))
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body["can_request"], true);
    assert_eq!(body["can_request_4k"], false);
    assert!(body["max_quality_profile_id"].is_null());

    set_user_settings(
        &app,
        "erin",
        serde_json::json!({
            "can_request": true,
            "can_request_4k": true,
            "max_quality_profile_id": "uhd-2160p"
        }),
    )
    .await;
    let res = app
        .oneshot(get("/api/v1/users/erin/settings"))
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body["can_request_4k"], true);
    assert_eq!(body["max_quality_profile_id"], "uhd-2160p");
}
