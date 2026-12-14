//! Guest links: redeem a token into a view-only session with its own progress.
#![cfg(feature = "media")]

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode, header};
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
            path: dir.path().join("guest.db"),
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
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES
            ('m1','Movie','First',2024,'/tmp/g1.mp4',10,'2026-01-01T00:00:00Z'),
            ('m2','Movie','Second',2024,'/tmp/g2.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    (router, pool, dir)
}

fn request(from: &str, mut req: Request<Body>) -> Request<Body> {
    let addr: SocketAddr = format!("{from}:5000").parse().unwrap();
    req.extensions_mut().insert(ConnectInfo(addr));
    req
}

async fn call(app: &Router, req: Request<Body>) -> axum::response::Response {
    app.clone().oneshot(req).await.unwrap()
}

fn get(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

fn as_admin(uri: &str, method: &str, body: Option<&str>) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("x-forwarded-user", "owner")
        .header("x-forwarded-groups", "admin")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.unwrap_or("{}").to_string()))
        .unwrap()
}

fn as_guest(uri: &str, cookie: &str, method: &str, body: Option<&str>) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, format!("onr_guest={cookie}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.unwrap_or("{}").to_string()))
        .unwrap()
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
}

fn set_cookie_token(response: &axum::response::Response) -> Option<String> {
    let raw = response.headers().get(header::SET_COOKIE)?.to_str().ok()?;
    raw.strip_prefix("onr_guest=")?
        .split(';')
        .next()
        .map(str::to_string)
}

async fn create_link(app: &Router, body: serde_json::Value) -> String {
    let req = as_admin("/api/v1/guest-links", "POST", Some(&body.to_string()));
    let res = call(app, req).await;
    assert_eq!(res.status(), StatusCode::OK);
    json(res).await["token"].as_str().unwrap().to_string()
}

async fn redeem(app: &Router, token: &str, from: &str) -> axum::response::Response {
    call(app, request(from, get(&format!("/g/{token}")))).await
}

#[tokio::test]
async fn item_link_is_scoped_and_progress_stays_separate() {
    let (app, pool, _dir) = app().await;
    let token = create_link(
        &app,
        serde_json::json!({
            "label": "Alice",
            "scope": "item",
            "item_id": "m1",
            "expires_hours": 24,
            "max_uses": 2,
            "max_per_ip": 2
        }),
    )
    .await;
    let res = redeem(&app, &token, "10.0.0.2").await;
    assert_eq!(res.status(), StatusCode::FOUND);
    assert_eq!(res.headers().get(header::LOCATION).unwrap(), "/");
    let cookie = set_cookie_token(&res).expect("guest cookie");

    // The app shell and its assets stay reachable so the guest page can render.
    let shell = call(
        &app,
        Request::builder()
            .uri("/")
            .header(header::COOKIE, format!("onr_guest={cookie}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_ne!(shell.status(), StatusCode::FORBIDDEN);
    let metrics = call(
        &app,
        Request::builder()
            .uri("/metrics")
            .header(header::COOKIE, format!("onr_guest={cookie}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(metrics.status(), StatusCode::FORBIDDEN);

    let status_response = call(&app, as_guest("/api/v1/guest", &cookie, "GET", None)).await;
    assert_eq!(
        status_response
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-store")
    );
    let status = json(status_response).await;
    assert_eq!(status["guest"], true);
    assert_eq!(status["scope"], "item");
    assert_eq!(status["item_id"], "m1");
    assert_eq!(status["label"], "Alice");

    // The list only exposes the invited item.
    let items = json(call(&app, as_guest("/api/v1/items", &cookie, "GET", None)).await).await;
    let ids: Vec<&str> = items
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect();
    assert_eq!(ids, vec!["m1"]);

    // Guest progress writes its own row and never touches playback_state.
    let res = call(
        &app,
        as_guest(
            "/api/v1/items/m1/playback",
            &cookie,
            "POST",
            Some(r#"{"position_seconds":42.0,"watched":false}"#),
        ),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let item = json(call(&app, as_guest("/api/v1/items", &cookie, "GET", None)).await).await;
    assert_eq!(item[0]["resume_seconds"], 42.0);
    let owner = json(call(&app, request("127.0.0.1", get("/api/v1/items"))).await).await;
    assert_eq!(owner.as_array().unwrap().len(), 2);
    let m1 = owner
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "m1")
        .unwrap();
    assert_eq!(m1["resume_seconds"], 0.0);
    let owner_progress =
        json(call(&app, request("127.0.0.1", get("/api/v1/items/m1/playback"))).await).await;
    assert_eq!(owner_progress["position_seconds"], 0.0);

    // A second item is not reachable and every write outside progress is refused.
    let res = call(&app, as_guest("/api/v1/items/m2", &cookie, "GET", None)).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let res = call(
        &app,
        as_guest("/api/v1/items/m1/monitor", &cookie, "POST", Some("{}")),
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = call(&app, as_guest("/api/v1/items/m1", &cookie, "DELETE", None)).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = call(&app, as_guest("/api/v1/users", &cookie, "GET", None)).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = call(&app, as_guest("/api/v1/guest-links", &cookie, "GET", None)).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Changing the owner row later still does not show up for the guest.
    sqlx::query("UPDATE guest_progress SET watched = 1 WHERE item_id = 'm1'")
        .execute(&pool)
        .await
        .unwrap();
    let item = json(call(&app, as_guest("/api/v1/items", &cookie, "GET", None)).await).await;
    assert_eq!(item[0]["watched"], true);
    let get_back = json(
        call(
            &app,
            as_guest("/api/v1/items/m1/playback", &cookie, "GET", None),
        )
        .await,
    )
    .await;
    assert_eq!(get_back["watched"], true);
}

#[tokio::test]
async fn limits_revoke_and_expiry_refuse_new_or_existing_sessions() {
    let (app, pool, _dir) = app().await;

    // One open only.
    let token = create_link(
        &app,
        serde_json::json!({"scope": "library", "expires_hours": 24, "max_uses": 1, "max_per_ip": 5}),
    )
    .await;
    let first = redeem(&app, &token, "10.0.0.2").await;
    assert_eq!(first.status(), StatusCode::FOUND);
    assert!(set_cookie_token(&first).is_some());
    let second = redeem(&app, &token, "10.0.0.3").await;
    assert_eq!(
        second.headers().get(header::LOCATION).unwrap(),
        "/?guest_error=used_up"
    );

    // One viewer per address.
    let token = create_link(
        &app,
        serde_json::json!({"scope": "library", "expires_hours": 24, "max_uses": 5, "max_per_ip": 1}),
    )
    .await;
    let first = redeem(&app, &token, "10.0.0.2").await;
    assert!(set_cookie_token(&first).is_some());
    let second = redeem(&app, &token, "10.0.0.2").await;
    assert_eq!(
        second.headers().get(header::LOCATION).unwrap(),
        "/?guest_error=ip_limit"
    );
    let other = redeem(&app, &token, "10.0.0.3").await;
    assert!(set_cookie_token(&other).is_some());

    // Reopening with the same session does not spend another use.
    let cookie = set_cookie_token(&other).unwrap();
    let req = Request::builder()
        .uri(format!("/g/{token}"))
        .header(header::COOKIE, format!("onr_guest={cookie}"))
        .body(Body::empty())
        .unwrap();
    let again = call(&app, request("127.0.0.3", req)).await;
    assert_eq!(again.headers().get(header::LOCATION).unwrap(), "/");
    assert_eq!(set_cookie_token(&again).unwrap(), cookie);

    // Expired link: existing cookie is refused, redeem says expired.
    let token = create_link(
        &app,
        serde_json::json!({"scope": "library", "expires_hours": 24}),
    )
    .await;
    let res = redeem(&app, &token, "10.0.0.4").await;
    let cookie = set_cookie_token(&res).unwrap();
    sqlx::query("UPDATE guest_links SET expires_at = datetime('now', '-1 hour') WHERE token = ?")
        .bind(&token)
        .execute(&pool)
        .await
        .unwrap();
    let res = call(&app, as_guest("/api/v1/items", &cookie, "GET", None)).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let res = call(&app, as_guest("/api/v1/guest", &cookie, "GET", None)).await;
    assert_eq!(json(res).await["error"], "expired");
    let res = redeem(&app, &token, "10.0.0.4").await;
    assert_eq!(
        res.headers().get(header::LOCATION).unwrap(),
        "/?guest_error=expired"
    );

    // Revoked link ends its live session.
    let token = create_link(
        &app,
        serde_json::json!({"label": "revoke-me", "scope": "library", "expires_hours": 24}),
    )
    .await;
    let res = redeem(&app, &token, "10.0.0.5").await;
    let cookie = set_cookie_token(&res).unwrap();
    let links = json(call(&app, as_admin("/api/v1/guest-links", "GET", None)).await).await;
    let id = links
        .as_array()
        .unwrap()
        .iter()
        .find(|link| link["label"] == "revoke-me")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let res = call(
        &app,
        as_admin(&format!("/api/v1/guest-links/{id}"), "DELETE", None),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let res = call(&app, as_guest("/api/v1/items", &cookie, "GET", None)).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let res = call(&app, as_guest("/api/v1/guest", &cookie, "GET", None)).await;
    assert_eq!(json(res).await["error"], "revoked");
}

#[tokio::test]
async fn preview_bots_do_not_spend_an_open_and_loopback_ip_is_not_counted() {
    let (app, _pool, _dir) = app().await;

    // A link preview fetches the URL without opening it: no session, no cookie.
    let token = create_link(
        &app,
        serde_json::json!({"scope": "library", "expires_hours": 24, "max_uses": 1, "max_per_ip": 1}),
    )
    .await;
    let req = Request::builder()
        .uri(format!("/g/{token}"))
        .header(
            header::USER_AGENT,
            "Mozilla/5.0 (compatible; Discordbot/2.0; +https://discordapp.com)",
        )
        .body(Body::empty())
        .unwrap();
    let res = call(&app, request("10.0.0.2", req)).await;
    assert_eq!(res.status(), StatusCode::FOUND);
    assert!(set_cookie_token(&res).is_none());
    let real = redeem(&app, &token, "10.0.0.2").await;
    assert!(
        set_cookie_token(&real).is_some(),
        "the person can still open it"
    );

    // Behind a proxy all guests resolve to loopback, so the per-IP cap must not
    // block the second visitor sharing that address.
    let token = create_link(
        &app,
        serde_json::json!({"scope": "library", "expires_hours": 24, "max_uses": 5, "max_per_ip": 1}),
    )
    .await;
    let first = redeem(&app, &token, "127.0.0.2").await;
    assert!(set_cookie_token(&first).is_some());
    let second = redeem(&app, &token, "127.0.0.2").await;
    assert!(set_cookie_token(&second).is_some());
}

#[tokio::test]
async fn unknown_token_and_non_admin_are_refused() {
    let (app, _pool, _dir) = app().await;
    let res = redeem(&app, "doesnotexist", "10.0.0.2").await;
    assert_eq!(
        res.headers().get(header::LOCATION).unwrap(),
        "/?guest_error=not_found"
    );

    // A non-admin proxy user cannot manage guest links.
    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/v1/guest-links")
        .header("x-forwarded-user", "bob")
        .body(Body::empty())
        .unwrap();
    let res = call(&app, req).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}
