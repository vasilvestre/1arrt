use axum::body::Body;
use axum::http::{Request, StatusCode};
use onerarrt::auth::CurrentUser;
use onerarrt::jellyfin;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn body_json(res: axum::http::Response<Body>) -> Value {
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

/// Log in and return the access token the server issued.
async fn login(app: &axum::Router, user: &str) -> String {
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/Users/AuthenticateByName")
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({"Username": user, "Pw": "secret"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    body_json(res).await["AccessToken"]
        .as_str()
        .expect("access token")
        .to_string()
}

/// Report a playing session under `token`, so it shows up in `/Sessions`.
async fn start_session(app: &axum::Router, token: &str, play_session_id: &str) {
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/Sessions/Playing")
                .header("content-type", "application/json")
                .header("X-Emby-Token", token)
                .body(Body::from(
                    json!({"ItemId": "item1", "PlaySessionId": play_session_id}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
}

fn admin() -> CurrentUser {
    CurrentUser {
        id: Some("admin-id".into()),
        name: "admin".into(),
        role: "admin".into(),
    }
}

fn plain_user() -> CurrentUser {
    CurrentUser {
        id: Some("user-id".into()),
        name: "bob".into(),
        role: "user".into(),
    }
}

#[tokio::test]
async fn admin_revokes_other_session_and_its_token() {
    let app = jellyfin::router();
    let token_a = login(&app, "alice").await;
    let token_b = login(&app, "bob").await;
    assert_ne!(token_a, token_b, "each login gets a fresh token");

    start_session(&app, &token_a, "ps-a").await;
    start_session(&app, &token_b, "ps-b").await;

    // Both sessions are listed.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Sessions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 2);

    // Admin revokes alice's session.
    let mut req = Request::builder()
        .method("DELETE")
        .uri("/Sessions/ps-a")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(admin());
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    // The revoked session is gone from the list.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Sessions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let list = body_json(res).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["Id"], "ps-b");

    // The revoked token is rejected; the other still works.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Sessions")
                .header("X-Emby-Token", &token_a)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Sessions")
                .header("X-Emby-Token", &token_b)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // A fresh login still works and yields a new token.
    let token_c = login(&app, "alice").await;
    assert_ne!(token_c, token_a);
    let res = app
        .oneshot(
            Request::builder()
                .uri("/Sessions")
                .header("X-Emby-Token", &token_c)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn revoke_alias_under_api_v1() {
    let app = jellyfin::router();
    let token = login(&app, "alice").await;
    start_session(&app, &token, "ps-a").await;

    let mut req = Request::builder()
        .method("DELETE")
        .uri("/api/v1/sessions/ps-a")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(admin());
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    let res = app
        .oneshot(
            Request::builder()
                .uri("/Sessions")
                .header("X-Emby-Token", &token)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn non_admin_is_forbidden() {
    let app = jellyfin::router();
    let token = login(&app, "alice").await;
    start_session(&app, &token, "ps-a").await;

    let mut req = Request::builder()
        .method("DELETE")
        .uri("/Sessions/ps-a")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(plain_user());
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let body = body_json(res).await;
    assert!(
        body.get("error").is_some(),
        "a refused revoke returns a JSON error body: {body}"
    );

    // The session survives a refused revoke.
    let res = app
        .oneshot(
            Request::builder()
                .uri("/Sessions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn unknown_session_is_not_found() {
    let app = jellyfin::router();
    let mut req = Request::builder()
        .method("DELETE")
        .uri("/Sessions/does-not-exist")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(admin());
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn sessions_api_lists_reported_session() {
    let app = jellyfin::router();
    let token = login(&app, "alice").await;
    start_session(&app, &token, "ps-api").await;

    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/sessions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let rows = body_json(res).await;
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["item_id"], "item1");
    assert_eq!(rows[0]["id"], "ps-api");
}
