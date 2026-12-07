#![cfg(feature = "arr")]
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
        access: None,
        url_base: String::new(),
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

#[tokio::test]
async fn user_libraries_and_parental_rating_round_trip() {
    let (_dir, _pool, app) = app().await;
    let set = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/users/alice/libraries")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"libraries":["Movies","Anime"]}"#))
        .unwrap();
    let res = app.clone().oneshot(set).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .clone()
        .oneshot(get("/api/v1/users/alice/libraries"))
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body["libraries"], serde_json::json!(["Anime", "Movies"]));

    let set = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/users/alice/settings")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"max_rating":"PG-13"}"#))
        .unwrap();
    app.clone().oneshot(set).await.unwrap();

    let res = app
        .oneshot(get("/api/v1/users/alice/settings"))
        .await
        .unwrap();
    assert_eq!(body_json(res).await["max_rating"], "PG-13");
}

#[tokio::test]
async fn import_list_sync_creates_pending_requests() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/list.json"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string(r#"[{"title":"Dune","year":2021,"kind":"movie"},"Alien"]"#),
        )
        .mount(&server)
        .await;

    let (_dir, _pool, app) = app().await;
    let add = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/import-lists")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(
            r#"{{"name":"demo","kind":"json","url":"{}/list.json"}}"#,
            server.uri()
        )))
        .unwrap();
    let res = app.clone().oneshot(add).await.unwrap();
    let id = body_json(res).await["id"].as_i64().unwrap();

    let sync = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/import-lists/{id}/sync"))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(sync).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body["created"], 2);

    let res = app.oneshot(get("/api/v1/requests")).await.unwrap();
    let requests = body_json(res).await;
    assert_eq!(requests.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn sync_manifest_and_download_round_trip() {
    let (dir, pool, app) = app().await;
    let file = dir.path().join("movie.mp4");
    tokio::fs::write(&file, b"0123456789").await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('m1','Movie','Offline Movie',2024,?,10,'2026-01-01T00:00:00Z')",
    )
    .bind(file.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();

    let res = app
        .clone()
        .oneshot(get("/api/v1/sync/manifest"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body["items"][0]["id"], "m1");
    assert_eq!(
        body["items"][0]["download_url"],
        "/api/v1/items/m1/download"
    );

    let res = app.oneshot(get("/api/v1/items/m1/download")).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(&bytes[..], b"0123456789");
}

#[tokio::test]
async fn proxy_identity_is_persisted_and_returned() {
    let (_dir, pool, _app) = app().await;
    let metrics = onerarrt::web::Metrics::new().unwrap();
    let app = onerarrt::web::router(AppState::default(), pool.clone(), metrics);

    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/version")
                .header("x-forwarded-user", "alice")
                .header("x-forwarded-groups", "users")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers().get("x-onerarrt-user").unwrap(), "alice");

    let role: Option<String> = sqlx::query_scalar("SELECT role FROM users WHERE name = 'alice'")
        .fetch_optional(&pool)
        .await
        .unwrap();
    assert_eq!(role.as_deref(), Some("user"));
}

#[tokio::test]
async fn request_quota_is_enforced() {
    let (_dir, _pool, app) = app().await;
    let quota = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/users/bob/quota")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"limit_per_period":1,"period_days":7}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(quota).await.unwrap().status(),
        StatusCode::OK
    );

    let mk = || {
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/requests")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                r#"{"title":"Quota Movie","kind":"movie","requested_by":"bob"}"#,
            ))
            .unwrap()
    };
    assert_eq!(
        app.clone().oneshot(mk()).await.unwrap().status(),
        StatusCode::CREATED
    );
    assert_eq!(
        app.clone().oneshot(mk()).await.unwrap().status(),
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn watchlist_import_creates_requests() {
    let (_dir, _pool, app) = app().await;
    let add = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/users/carol/watchlist")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"title":"Watch Movie","year":2022,"kind":"movie"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(add).await.unwrap().status(),
        StatusCode::CREATED
    );

    let import = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/users/carol/watchlist/import")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(import).await.unwrap();
    assert_eq!(body_json(res).await["created"], 1);

    let res = app
        .oneshot(get("/api/v1/users/carol/watchlist"))
        .await
        .unwrap();
    assert_eq!(body_json(res).await["items"][0]["title"], "Watch Movie");
}

#[tokio::test]
async fn cutoff_unmet_lists_low_quality_items() {
    let (_dir, pool, app) = app().await;
    for (id, quality) in [("low", "480p"), ("high", "1080p")] {
        sqlx::query(
            "INSERT INTO media_items (id, kind, title, year, path, size, mtime, quality_profile, metadata_json)
             VALUES (?, 'Movie', ?, 2024, ?, 10, '2026-01-01T00:00:00Z', 'hd-1080p', ?)",
        )
        .bind(id)
        .bind(format!("{id} movie"))
        .bind(format!("/tmp/{id}.mp4"))
        .bind(format!("{{\"quality\":\"{quality}\"}}"))
        .execute(&pool)
        .await
        .unwrap();
    }
    let res = app.oneshot(get("/api/v1/cutoff-unmet")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["id"], "low");
    assert_eq!(body[0]["cutoff"], "1080p");
}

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
async fn tmdb_import_list_sync_parses_items() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/list"))
        .respond_with(ResponseTemplate::new(200).set_body_string(
            r#"{"items":[{"title":"Dune","release_date":"2021-10-22","media_type":"movie"},{"name":"Dark","first_air_date":"2017-12-01","media_type":"tv"}]}"#,
        ))
        .mount(&server)
        .await;

    let (_dir, _pool, app) = app().await;
    let add = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/import-lists")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(
            r#"{{"name":"tmdb","kind":"tmdb","url":"{}/list","api_key":"key"}}"#,
            server.uri()
        )))
        .unwrap();
    let id = body_json(app.clone().oneshot(add).await.unwrap()).await["id"]
        .as_i64()
        .unwrap();

    let sync = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/import-lists/{id}/sync"))
        .body(Body::empty())
        .unwrap();
    let res = app.oneshot(sync).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body["parsed"], 2);
    assert_eq!(body["created"], 2);
}

#[tokio::test]
async fn delay_profiles_and_restrictions_filter_search() {
    let (_dir, _pool, app) = app().await;

    let add_delay = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/delay-profiles")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"name":"usenet delay","minutes":15,"protocol":"usenet"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(add_delay).await.unwrap().status(),
        StatusCode::CREATED
    );

    let add_restriction = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/restrictions")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"name":"only zzz","required":["zzz"]}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(add_restriction).await.unwrap().status(),
        StatusCode::CREATED
    );

    let res = app
        .clone()
        .oneshot(get("/api/v1/delay-profiles"))
        .await
        .unwrap();
    assert_eq!(body_json(res).await[0]["minutes"], 15);

    let res = app.oneshot(get("/api/v1/search?q=sample")).await.unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 0);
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
async fn blacklist_filters_search_results() {
    let (_dir, _pool, app) = app().await;
    let add = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/blacklist")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"title":"Sample result for sample","reason":"bad release"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(add).await.unwrap().status(),
        StatusCode::CREATED
    );

    let res = app.clone().oneshot(get("/api/v1/blacklist")).await.unwrap();
    assert_eq!(body_json(res).await[0]["title"], "Sample result for sample");

    let res = app.oneshot(get("/api/v1/search?q=sample")).await.unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 0);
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
async fn upgrade_reports_cutoff_status() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime, quality_profile, metadata_json)
         VALUES ('up1','Movie','Ready Movie',2024,'/tmp/up1.mp4',10,'2026-01-01T00:00:00Z','hd-1080p','{\"quality\":\"1080p\"}')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let res = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/items/up1/upgrade")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body["upgraded"], false);
    assert_eq!(body["reason"], "cut-off already met");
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
async fn nfo_write_then_read() {
    let (dir, pool, app) = app().await;
    let video = dir.path().join("movie.mp4");
    tokio::fs::write(&video, b"x").await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('n1','Movie','NFO Movie',2024,?,1,'2026-01-01T00:00:00Z')",
    )
    .bind(video.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();

    let write = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/items/n1/nfo")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(write).await.unwrap().status(),
        StatusCode::OK
    );

    let res = app.oneshot(get("/api/v1/items/n1/nfo")).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&bytes).contains("NFO Movie"));
}

#[tokio::test]
async fn manual_import_and_failure_report() {
    use std::sync::{Arc, Mutex};
    let (dir, pool, _) = app().await;
    let library = dir.path().join("library");
    let trash = dir.path().join("trash");
    let source = dir.path().join("manual.mkv");
    tokio::fs::write(&source, b"manual-bytes").await.unwrap();

    let mut state = AppState::from_pool(pool.clone()).await.unwrap();
    state.roots = Arc::new(Mutex::new(Roots {
        movies: Some(library),
        trash: Some(trash),
        ..Default::default()
    }));
    let app = router_with_state(state);

    let import = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/import/manual")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({"source": source.to_string_lossy(), "title":"Manual Movie"})
                .to_string(),
        ))
        .unwrap();
    let res = app.clone().oneshot(import).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await["status"], "imported");

    let res = app.oneshot(get("/api/v1/import/failures")).await.unwrap();
    assert!(body_json(res).await.is_array());
}

#[tokio::test]
async fn release_filters_match_titles() {
    let (_dir, _pool, app) = app().await;
    let add = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/filters")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"name":"hd only","required":["1080p"],"ignored":["cam"],"action":"grab"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(add).await.unwrap().status(),
        StatusCode::CREATED
    );

    let test = |title: &str| {
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/filters/test")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({"title": title, "size": 1000}).to_string(),
            ))
            .unwrap()
    };

    let res = app.clone().oneshot(test("Movie.1080p.WEB")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body["action"], "grab");
    assert_eq!(body["matched"][0], "hd only");

    let res = app.oneshot(test("Movie.CAM.1080p")).await.unwrap();
    assert_eq!(body_json(res).await["action"], "none");
}

#[tokio::test]
async fn scheduled_trash_source_syncs() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/trash.json"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string(r#"{"profiles":[],"custom_formats":[{"name":"DV","score":80}]}"#),
        )
        .mount(&server)
        .await;

    let (_dir, _pool, app) = app().await;
    let add = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/trash/sources")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(
            r#"{{"name":"guide","url":"{}/trash.json","interval_minutes":60}}"#,
            server.uri()
        )))
        .unwrap();
    let id = body_json(app.clone().oneshot(add).await.unwrap()).await["id"]
        .as_i64()
        .unwrap();

    let sync = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/trash/sources/{id}/sync"))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(sync).await.unwrap();
    assert_eq!(body_json(res).await["custom_formats"], 1);

    let res = app.oneshot(get("/api/v1/trash/sources")).await.unwrap();
    assert!(body_json(res).await[0]["last_run"].is_string());
}

#[tokio::test]
async fn per_item_path_override() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('pp1','Movie','Path Movie',2024,'/tmp/pp1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let set = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/items/pp1/path")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"path":"/media/custom/Path Movie (2024)"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(set).await.unwrap().status(),
        StatusCode::OK
    );

    let res = app.oneshot(get("/api/v1/items/pp1")).await.unwrap();
    assert_eq!(
        body_json(res).await["target_path"],
        "/media/custom/Path Movie (2024)"
    );
}

#[tokio::test]
async fn subtitle_upgrade_redownloads_existing_language() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/subtitles"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"data":[{"attributes":{"language":"en","release":"x","download_count":5,"files":[{"file_id":42}]}}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    let link = format!("{}/file.srt", server.uri());
    Mock::given(method("POST"))
        .and(path("/api/v1/download"))
        .respond_with(ResponseTemplate::new(200).set_body_string(format!(r#"{{"link":"{link}"}}"#)))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/file.srt"))
        .respond_with(ResponseTemplate::new(200).set_body_string("NEW SUBS"))
        .mount(&server)
        .await;

    unsafe {
        std::env::set_var("ONERARRT_OPENSUBTITLES_API_KEY", "test-key");
        std::env::set_var("ONERARRT_OPENSUBTITLES_BASE_URL", server.uri());
    }

    let (dir, pool, app) = app().await;
    let media = dir.path().join("movie.mkv");
    tokio::fs::write(&media, b"x").await.unwrap();
    let sidecar = dir.path().join("movie.en.srt");
    tokio::fs::write(&sidecar, b"OLD").await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('su1','Movie','Movie',2024,?,1,'2026-01-01T00:00:00Z')",
    )
    .bind(media.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO subtitles (path, language, format) VALUES (?, 'en', 'srt')")
        .bind(sidecar.to_string_lossy().to_string())
        .execute(&pool)
        .await
        .unwrap();

    let upgrade = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/subtitles/upgrade")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"item_id":"su1"}"#))
        .unwrap();
    let res = app.oneshot(upgrade).await.unwrap();
    assert_eq!(body_json(res).await["upgraded"], 1);
    let content = tokio::fs::read_to_string(&sidecar).await.unwrap();
    assert_eq!(content, "NEW SUBS");

    unsafe {
        std::env::remove_var("ONERARRT_OPENSUBTITLES_API_KEY");
        std::env::remove_var("ONERARRT_OPENSUBTITLES_BASE_URL");
    }
}

#[tokio::test]
async fn multiple_download_clients_registry() {
    let (_dir, _pool, app) = app().await;
    for name in ["alpha", "beta"] {
        let add = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/download-clients")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({
                    "name": name,
                    "kind": "qbittorrent",
                    "url": "http://127.0.0.1:1",
                    "username": "admin",
                    "password": "secret"
                })
                .to_string(),
            ))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(add).await.unwrap().status(),
            StatusCode::OK
        );
    }

    let res = app
        .clone()
        .oneshot(get("/api/v1/download-clients"))
        .await
        .unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 2);

    let delete = Request::builder()
        .method(Method::DELETE)
        .uri("/api/v1/download-clients/alpha")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(delete).await.unwrap().status(),
        StatusCode::OK
    );

    let res = app
        .clone()
        .oneshot(get("/api/v1/download-clients"))
        .await
        .unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 1);

    let grab = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/downloads")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({"url":"magnet:?xt=urn:btih:abc","client":"missing"}).to_string(),
        ))
        .unwrap();
    assert_eq!(
        app.oneshot(grab).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn automations_evaluate_and_report() {
    let (_dir, _pool, app) = app().await;
    let filter = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/filters")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"name":"f1","required":["1080p"]}"#))
        .unwrap();
    let filter_id = body_json(app.clone().oneshot(filter).await.unwrap()).await["id"]
        .as_i64()
        .unwrap();

    let automation = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/automations")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({"name":"auto","filter_id": filter_id}).to_string(),
        ))
        .unwrap();
    let id = body_json(app.clone().oneshot(automation).await.unwrap()).await["id"]
        .as_i64()
        .unwrap();

    let run = |title: &str| {
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/v1/automations/{id}/run"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({"title": title, "size": 1000}).to_string(),
            ))
            .unwrap()
    };
    let res = app.clone().oneshot(run("Show.1080p")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body["matched"], true);
    assert_eq!(body["grabbed"], false);

    let res = app.clone().oneshot(run("Show.720p")).await.unwrap();
    assert_eq!(body_json(res).await["matched"], false);

    let res = app.oneshot(get("/api/v1/automations")).await.unwrap();
    assert_eq!(body_json(res).await[0]["name"], "auto");
}

#[tokio::test]
async fn crossseed_detects_matching_item() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('cs1','Movie','The Matrix',1999,'/tmp/cs1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let detect = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/crossseed")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"info_hash":"ABCDEF","name":"The.Matrix.1999.1080p.BluRay"}"#,
        ))
        .unwrap();
    let res = app.clone().oneshot(detect).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    assert_eq!(body_json(res).await["matches"][0], "cs1");

    let res = app.oneshot(get("/api/v1/crossseed")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body[0]["item_id"], "cs1");
    assert_eq!(body[0]["info_hash"], "abcdef");
}

#[tokio::test]
async fn irc_networks_and_announce_ingestion() {
    let (_dir, _pool, app) = app().await;
    let network = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/irc/networks")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r##"{"name":"testnet","host":"irc.example","nick":"onerarrt","channels":["#tv"]}"##,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(network).await.unwrap().status(),
        StatusCode::CREATED
    );
    let res = app
        .clone()
        .oneshot(get("/api/v1/irc/networks"))
        .await
        .unwrap();
    assert_eq!(body_json(res).await[0]["name"], "testnet");

    let filter = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/filters")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"name":"hd","required":["1080p"]}"#))
        .unwrap();
    app.clone().oneshot(filter).await.unwrap();

    let ingest = |title: &str| {
        Request::builder()
            .method(Method::POST)
            .uri("/api/v1/irc/announces")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::json!({"network":"testnet","channel":"#tv","title":title,"size":1000})
                    .to_string(),
            ))
            .unwrap()
    };
    let res = app.clone().oneshot(ingest("Show.1080p.WEB")).await.unwrap();
    assert_eq!(body_json(res).await["status"], "matched");
    let res = app.clone().oneshot(ingest("Show.720p")).await.unwrap();
    assert_eq!(body_json(res).await["status"], "ignored");

    let res = app.oneshot(get("/api/v1/irc/announces")).await.unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn add_item_creates_monitored_placeholder() {
    let (_dir, _pool, app) = app().await;
    let add = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/items/add")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"title":"New Movie","year":2025,"kind":"movie","tmdb_id":12345}"#,
        ))
        .unwrap();
    let res = app.clone().oneshot(add).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let body = body_json(res).await;
    assert_eq!(body["title"], "New Movie");
    assert_eq!(body["monitor_mode"], "all");

    let res = app.clone().oneshot(get("/api/v1/wanted")).await.unwrap();
    let wanted = body_json(res).await;
    assert_eq!(wanted[0]["title"], "New Movie");
}

#[tokio::test]
async fn encoder_capabilities_endpoint() {
    let (_dir, _pool, app) = app().await;
    let res = app.oneshot(get("/api/v1/system/encoders")).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert!(body["encoder"].is_string());
    assert!(body["hardware"].is_boolean());
    assert!(body["available"].is_array());
    assert!(
        body["available"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("software"))
    );
}

#[tokio::test]
async fn quality_explain_endpoint() {
    let (_dir, _pool, app) = app().await;
    let explain = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/quality/explain")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"profile":"hd-1080p","title":"Movie.1080p.BluRay","size":1000000}"#,
        ))
        .unwrap();
    let res = app.oneshot(explain).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body["profile"], "HD 1080p");
    assert!(body["reason"].as_str().unwrap().contains("1080p"));
}

#[tokio::test]
async fn media_info_reports_ffprobe_summary() {
    let ok = std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    if !ok {
        return;
    }
    let (dir, pool, app) = app().await;
    let video = dir.path().join("info.mp4");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=320x240:d=2",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&video)
        .status()
        .unwrap();
    assert!(status.success());
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('mi1','Movie','Info Movie',2024,?,10,'2026-01-01T00:00:00Z')",
    )
    .bind(video.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();

    let res = app
        .oneshot(get("/api/v1/items/mi1/media-info"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body["container"], "mp4");
    assert!(body["duration_seconds"].as_f64().unwrap_or(0.0) > 0.0);
}

#[tokio::test]
async fn move_item_relocates_and_updates_path() {
    let (dir, pool, app) = app().await;
    let source = dir.path().join("old.mkv");
    tokio::fs::write(&source, b"data").await.unwrap();
    let destination = dir.path().join("new").join("new.mkv");
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('mv1','Movie','Move Movie',2024,?,4,'2026-01-01T00:00:00Z')",
    )
    .bind(source.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();

    let mv = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/items/mv1/move")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({"destination": destination.to_string_lossy()}).to_string(),
        ))
        .unwrap();
    let res = app.clone().oneshot(mv).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(destination.is_file());
    assert!(!source.exists());

    let res = app.oneshot(get("/api/v1/items/mv1")).await.unwrap();
    assert_eq!(
        body_json(res).await["path"],
        destination.to_string_lossy().as_ref()
    );
}

#[tokio::test]
async fn download_client_categories_and_tags_persist() {
    let (_dir, pool, app) = app().await;
    let add = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/download-clients")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"name":"tv","kind":"qbittorrent","url":"http://127.0.0.1:1","username":"u","password":"p","save_path":"/tv","category":"tv","tags":"tv,uhd"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(add).await.unwrap().status(),
        StatusCode::OK
    );

    let res = app.oneshot(get("/api/v1/download-clients")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body[0]["category"], "tv");
    assert_eq!(body[0]["tags"], "tv,uhd");

    let (category, tags): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT category, tags FROM download_clients WHERE name='tv'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(category.as_deref(), Some("tv"));
    assert_eq!(tags.as_deref(), Some("tv,uhd"));
}

#[tokio::test]
async fn subtitle_upgrade_all_processes_library() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/subtitles"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"data":[{"attributes":{"language":"en","release":"x","download_count":5,"files":[{"file_id":7}]}}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    let link = format!("{}/file.srt", server.uri());
    Mock::given(method("POST"))
        .and(path("/api/v1/download"))
        .respond_with(ResponseTemplate::new(200).set_body_string(format!(r#"{{"link":"{link}"}}"#)))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/file.srt"))
        .respond_with(ResponseTemplate::new(200).set_body_string("ALL SUBS"))
        .mount(&server)
        .await;
    unsafe {
        std::env::set_var("ONERARRT_OPENSUBTITLES_API_KEY", "test-key");
        std::env::set_var("ONERARRT_OPENSUBTITLES_BASE_URL", server.uri());
    }

    let (dir, pool, app) = app().await;
    let media = dir.path().join("all.mkv");
    tokio::fs::write(&media, b"x").await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('all1','Movie','All Movie',2024,?,1,'2026-01-01T00:00:00Z')",
    )
    .bind(media.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();

    let upgrade = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/subtitles/upgrade-all")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"languages":["en"]}"#))
        .unwrap();
    let res = app.oneshot(upgrade).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body["items"], 1);
    assert_eq!(body["upgraded"], 1);
    assert!(dir.path().join("all.en.srt").is_file());

    unsafe {
        std::env::remove_var("ONERARRT_OPENSUBTITLES_API_KEY");
        std::env::remove_var("ONERARRT_OPENSUBTITLES_BASE_URL");
    }
}

#[tokio::test]
async fn unified_search_across_media() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('us1','Movie','Matrix Reloaded',2003,'/tmp/us1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO requests (title, year, kind, status, requested_by) VALUES ('Matrix 4',2021,'movie','pending','x')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO subtitles (path, language, format) VALUES ('/tmp/Matrix.srt','en','srt')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let res = app
        .oneshot(get("/api/v1/search/all?q=matrix"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body["items"][0]["id"], "us1");
    assert_eq!(body["requests"][0]["title"], "Matrix 4");
    assert_eq!(body["subtitles"][0]["language"], "en");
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

#[tokio::test]
async fn free_space_reports_configured_roots() {
    use std::sync::{Arc, Mutex};
    let (dir, pool, _) = app().await;
    let library = dir.path().join("library");
    tokio::fs::create_dir_all(&library).await.unwrap();
    let mut state = AppState::from_pool(pool.clone()).await.unwrap();
    state.roots = Arc::new(Mutex::new(Roots {
        movies: Some(library.clone()),
        ..Default::default()
    }));
    let app = router_with_state(state);

    let res = app.oneshot(get("/api/v1/free-space")).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body[0]["kind"], "movies");
    assert!(body[0]["free_bytes"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn completed_download_scan_imports_files() {
    use std::sync::{Arc, Mutex};
    let (dir, pool, _) = app().await;
    let completed = dir.path().join("completed");
    tokio::fs::create_dir_all(&completed).await.unwrap();
    tokio::fs::write(completed.join("Movie.MKV"), b"bytes")
        .await
        .unwrap();
    tokio::fs::write(
        completed.join("Some.Show.S02E05.720p.WEB-GRP.mkv"),
        b"episode",
    )
    .await
    .unwrap();

    let mut state = AppState::from_pool(pool.clone()).await.unwrap();
    state.completed_downloads = Arc::new(Mutex::new(Some(completed.clone())));
    state.roots = Arc::new(Mutex::new(Roots {
        movies: Some(dir.path().join("library")),
        tv: Some(dir.path().join("tv")),
        ..Default::default()
    }));
    let app = router_with_state(state);

    let scan = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/import/scan")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(scan).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let reports = body_json(res).await;
    assert!(
        reports
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["status"] == "Imported"),
        "{reports}"
    );

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM imports WHERE status = 'imported'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 2);
    // The episode lands under the TV root with its season and episode numbers.
    let (season, episode, path): (i64, i64, String) =
        sqlx::query_as("SELECT season, episode, path FROM episodes")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((season, episode), (2, 5));
    assert!(
        path.ends_with("tv/Some Show/Season 02/Some Show - S02E05.mkv"),
        "{path}"
    );
}

#[cfg(feature = "webhooks_in")]
#[tokio::test]
async fn download_webhook_with_valid_token_imports_completed_files() {
    use std::sync::{Arc, Mutex};
    let (dir, pool, _) = app().await;
    let completed = dir.path().join("completed");
    tokio::fs::create_dir_all(&completed).await.unwrap();
    tokio::fs::write(completed.join("Movie.MKV"), b"bytes")
        .await
        .unwrap();

    let mut state = AppState::from_pool(pool.clone()).await.unwrap();
    state.completed_downloads = Arc::new(Mutex::new(Some(completed.clone())));
    state.roots = Arc::new(Mutex::new(Roots {
        movies: Some(dir.path().join("library")),
        tv: Some(dir.path().join("tv")),
        ..Default::default()
    }));
    let app = router_with_state(state);

    // Register a download client: this is the only place a webhook token is
    // ever handed out, exactly once, in this response.
    let create = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/download-clients")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({"name": "qbt", "url": "http://127.0.0.1:1"}).to_string(),
        ))
        .unwrap();
    let res = app.clone().oneshot(create).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let created = body_json(res).await;
    let token = created["webhook_token"]
        .as_str()
        .expect("webhook_token is returned once, on creation")
        .to_string();

    // A subsequent list never echoes the token back.
    let list = Request::builder()
        .uri("/api/v1/download-clients")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(list).await.unwrap();
    let listed = body_json(res).await;
    assert!(
        listed
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c.get("webhook_token").is_none()),
        "{listed}"
    );

    // Missing/invalid token is rejected.
    let unauth = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/webhooks/download/qbt")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(unauth).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    let bad_token = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/webhooks/download/qbt")
        .header("x-webhook-token", "not-the-token")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(bad_token).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    // The valid token triggers the same import-scan path `scan_imports` calls.
    let webhook = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/webhooks/download/qbt")
        .header("x-webhook-token", token)
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(webhook).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let reports = body_json(res).await;
    assert!(
        reports
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["status"] == "Imported"),
        "{reports}"
    );
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM imports WHERE status = 'imported'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn bulk_edit_updates_monitor_mode() {
    let (_dir, pool, app) = app().await;
    for id in ["b1", "b2", "b3"] {
        sqlx::query(
            "INSERT INTO media_items (id, kind, title, year, path, size, mtime, monitor_mode) VALUES (?, 'Movie', ?, 2024, ?, 10, '2026-01-01T00:00:00Z', 'all')",
        )
        .bind(id)
        .bind(format!("Bulk {id}"))
        .bind(format!("/tmp/{id}.mp4"))
        .execute(&pool)
        .await
        .unwrap();
    }
    let bulk = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/items/bulk")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"ids":["b1","b3"],"monitor_mode":"none"}"#))
        .unwrap();
    let res = app.oneshot(bulk).await.unwrap();
    assert_eq!(body_json(res).await["updated"], 2);

    let modes: Vec<(String, String)> =
        sqlx::query_as("SELECT id, monitor_mode FROM media_items ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(modes[0], ("b1".to_string(), "none".to_string()));
    assert_eq!(modes[1], ("b2".to_string(), "all".to_string()));
    assert_eq!(modes[2], ("b3".to_string(), "none".to_string()));
}

#[tokio::test]
async fn mass_delete_moves_file_to_trash() {
    use std::sync::{Arc, Mutex};
    let (dir, pool, _) = app().await;
    let media = dir.path().join("delete.mkv");
    tokio::fs::write(&media, b"bytes").await.unwrap();
    let trash = dir.path().join("trash");
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('md1','Movie','Delete Movie',2024,?,5,'2026-01-01T00:00:00Z')",
    )
    .bind(media.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();

    let mut state = AppState::from_pool(pool.clone()).await.unwrap();
    state.roots = Arc::new(Mutex::new(Roots {
        trash: Some(trash.clone()),
        ..Default::default()
    }));
    let app = router_with_state(state);

    let res = app
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/v1/items/md1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(!media.exists());
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_items WHERE id='md1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let mut found = false;
    for entry in std::fs::read_dir(&trash).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            for inner in std::fs::read_dir(path).unwrap() {
                if inner.unwrap().path().is_file() {
                    found = true;
                }
            }
        }
    }
    assert!(found);
}

#[tokio::test]
async fn wanted_lists_only_missing_monitored_items() {
    let (_dir, pool, app) = app().await;
    let present = _dir.path().join("present.mkv");
    tokio::fs::write(&present, b"x").await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime, monitor_mode) VALUES ('w1','Movie','Missing Movie',2024,'/tmp/definitely-missing.mkv',10,'2026-01-01T00:00:00Z','all')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime, monitor_mode) VALUES ('w2','Movie','Present Movie',2024,?,10,'2026-01-01T00:00:00Z','all')",
    )
    .bind(present.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime, monitor_mode) VALUES ('w3','Movie','Unmonitored Movie',2024,'/tmp/definitely-missing-3.mkv',10,'2026-01-01T00:00:00Z','none')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let res = app.oneshot(get("/api/v1/wanted")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["id"], "w1");
}

#[tokio::test]
async fn calendar_returns_recent_items() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('c1','Movie','Calendar Movie',2024,'/tmp/c1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let res = app.oneshot(get("/api/v1/calendar")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body[0]["id"], "c1");
    assert!(body[0]["date"].is_string());
}

#[tokio::test]
async fn per_item_profile_and_monitor_mode() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('pm1','Movie','Profile Movie',2024,'/tmp/pm1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let profile = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/items/pm1/profile")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"profile":"uhd-2160p"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(profile).await.unwrap().status(),
        StatusCode::OK
    );

    let monitor = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/items/pm1/monitor")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"mode":"future"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(monitor).await.unwrap().status(),
        StatusCode::OK
    );

    let res = app.oneshot(get("/api/v1/items/pm1")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body["quality_profile"], "uhd-2160p");
    assert_eq!(body["monitor_mode"], "future");
}

#[tokio::test]
async fn library_roots_round_trip() {
    let (_dir, _pool, app) = app().await;
    let set = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/roots")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"movies":"/media/movies","tv":"/media/tv","anime":"/media/anime","music":"/media/music"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(set).await.unwrap().status(),
        StatusCode::OK
    );
    let res = app.oneshot(get("/api/v1/roots")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body["movies"], "/media/movies");
    assert_eq!(body["tv"], "/media/tv");
}

#[tokio::test]
async fn collections_and_studios_crud() {
    let (_dir, pool, app) = app().await;
    let collection = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/collections")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"name":"Favorites"}"#))
        .unwrap();
    let res = app.clone().oneshot(collection).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let collection_id = body_json(res).await["id"].as_i64().unwrap();

    let studio = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/studios")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"name":"Warner"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(studio).await.unwrap().status(),
        StatusCode::CREATED
    );

    let res = app
        .clone()
        .oneshot(get("/api/v1/collections"))
        .await
        .unwrap();
    assert_eq!(body_json(res).await[0]["name"], "Favorites");

    let res = app.clone().oneshot(get("/api/v1/studios")).await.unwrap();
    assert_eq!(body_json(res).await[0]["name"], "Warner");

    let item = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/collections/{collection_id}/items"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"item_id":"x"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(item).await.unwrap().status(),
        StatusCode::CREATED
    );

    let res = app.oneshot(get("/api/v1/collections")).await.unwrap();
    assert_eq!(body_json(res).await[0]["name"], "Favorites");
    let _ = &pool;
}

#[tokio::test]
async fn notifications_crud() {
    let (_dir, _pool, app) = app().await;
    let add = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/notifications")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"name":"hook","url":"https://example.com/hook","events":["grab","import"]}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(add).await.unwrap().status(),
        StatusCode::CREATED
    );
    let res = app
        .clone()
        .oneshot(get("/api/v1/notifications"))
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body[0]["name"], "hook");
    assert!(body[0]["events"].as_str().unwrap().contains("grab"));
}

#[tokio::test]
async fn tags_attach_to_items() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('tg1','Movie','Tag Movie',2024,'/tmp/tg1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let tag = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/tags")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"name":"anime"}"#))
        .unwrap();
    let res = app.clone().oneshot(tag).await.unwrap();
    let tag_id = body_json(res).await["id"].as_i64().unwrap();

    let attach = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/items/tg1/tags")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"name":"anime"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(attach).await.unwrap().status(),
        StatusCode::CREATED
    );

    let res = app
        .clone()
        .oneshot(get("/api/v1/items/tg1/tags"))
        .await
        .unwrap();
    assert_eq!(body_json(res).await[0]["name"], "anime");

    let remove = Request::builder()
        .method(Method::DELETE)
        .uri(format!("/api/v1/items/tg1/tags/{tag_id}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(remove).await.unwrap().status(),
        StatusCode::OK
    );

    let res = app.oneshot(get("/api/v1/items/tg1/tags")).await.unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn password_reset_and_quickconnect() {
    let (_dir, pool, app) = app().await;

    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/auth/password-reset/request")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"user":"erin"}"#))
        .unwrap();
    let token = body_json(app.clone().oneshot(request).await.unwrap()).await["token"]
        .as_str()
        .unwrap()
        .to_string();

    let confirm = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/auth/password-reset/confirm")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({"token": token, "new_password":"supersecret"}).to_string(),
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(confirm).await.unwrap().status(),
        StatusCode::OK
    );
    let hash: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE name = 'erin'")
            .fetch_optional(&pool)
            .await
            .unwrap();
    assert!(hash.is_some());

    let init = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/quickconnect/initiate")
        .body(Body::empty())
        .unwrap();
    let code = body_json(app.clone().oneshot(init).await.unwrap()).await["Code"]
        .as_str()
        .unwrap()
        .to_string();

    let authorize = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/quickconnect/authorize")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({"code": code, "user":"frank"}).to_string(),
        ))
        .unwrap();
    app.clone().oneshot(authorize).await.unwrap();

    let res = app
        .oneshot(get(&format!("/api/v1/quickconnect/status?code={code}")))
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body["Authenticated"], true);
    assert_eq!(body["User"], "frank");
}

#[tokio::test]
async fn orphan_scan_finds_unindexed_files() {
    use std::sync::{Arc, Mutex};
    let (dir, pool, _) = app().await;
    let library = dir.path().join("library");
    tokio::fs::create_dir_all(&library).await.unwrap();
    let orphan = library.join("orphan.mkv");
    tokio::fs::write(&orphan, b"orphan").await.unwrap();

    let mut state = AppState::from_pool(pool.clone()).await.unwrap();
    state.roots = Arc::new(Mutex::new(Roots {
        movies: Some(library.clone()),
        ..Default::default()
    }));
    let app = router_with_state(state);

    let res = app.clone().oneshot(get("/api/v1/orphans")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body["count"], 1);
    assert_eq!(
        body["orphans"][0]["path"],
        orphan.to_string_lossy().as_ref()
    );

    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('o1','Movie','Orphan',2024,?,7,'2026-01-01T00:00:00Z')",
    )
    .bind(orphan.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();

    let res = app.oneshot(get("/api/v1/orphans")).await.unwrap();
    assert_eq!(body_json(res).await["count"], 0);
}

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
