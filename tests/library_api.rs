#![cfg(feature = "media")]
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
            path: directory.path().join("library-api.db"),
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

#[tokio::test]
async fn genres_and_persons_attach_to_items() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('gp1','Movie','Genre Movie',2024,'/tmp/gp1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let genres = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/items/gp1/genres")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"genres":["Action","Sci-Fi"]}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(genres).await.unwrap().status(),
        StatusCode::OK
    );

    let persons = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/items/gp1/persons")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"persons":[{"name":"Keanu"},{"name":"Lana","role":"director"}]}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(persons).await.unwrap().status(),
        StatusCode::OK
    );

    let res = app
        .clone()
        .oneshot(get("/api/v1/items/gp1/genres"))
        .await
        .unwrap();
    assert_eq!(body_json(res).await[0]["name"], "Action");

    let res = app.clone().oneshot(get("/api/v1/genres")).await.unwrap();
    assert_eq!(body_json(res).await[0]["count"], 1);

    let res = app.oneshot(get("/api/v1/persons")).await.unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn media_info_detects_embedded_subtitles() {
    let ok = std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    if !ok {
        return;
    }
    let (dir, pool, app) = app().await;
    let base = dir.path().join("base.mp4");
    assert!(
        std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=320x240:d=2",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&base)
            .status()
            .unwrap()
            .success()
    );
    let srt = dir.path().join("sub.srt");
    tokio::fs::write(&srt, b"1\n00:00:00,000 --> 00:00:01,000\nhello\n")
        .await
        .unwrap();
    let mkv = dir.path().join("embedded.mkv");
    assert!(
        std::process::Command::new("ffmpeg")
            .args(["-y", "-i"])
            .arg(&base)
            .args(["-i"])
            .arg(&srt)
            .args(["-c", "copy", "-c:s", "srt"])
            .arg(&mkv)
            .status()
            .unwrap()
            .success()
    );
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('es1','Movie','Embedded Subs',2024,?,10,'2026-01-01T00:00:00Z')",
    )
    .bind(mkv.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();

    let res = app
        .oneshot(get("/api/v1/items/es1/media-info"))
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body["embedded_subtitles"].as_array().unwrap().len(), 1);
}

#[cfg(feature = "arr")]
#[tokio::test]
async fn release_profiles_filter_search() {
    let (_dir, _pool, app) = app().await;
    let filter = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/release-profiles")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"name":"no sample","ignored":["sample"]}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(filter).await.unwrap().status(),
        StatusCode::CREATED
    );

    let res = app.oneshot(get("/api/v1/search?q=sample")).await.unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn failed_import_report_lists_failures() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO imports (source, destination, mode, status, reason) VALUES ('/bad.mkv', NULL, 'hardlink', 'failed', 'no space')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO imports (source, destination, mode, status, reason) VALUES ('/ok.mkv', '/media/ok.mkv', 'hardlink', 'imported', NULL)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let res = app.oneshot(get("/api/v1/import/failures")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["reason"], "no space");
}

#[tokio::test]
async fn identify_sets_tmdb_id() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('id1','Movie','Identify Movie',2024,'/tmp/id1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let identify = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/items/id1/identify")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"tmdb_id":603,"kind":"movie"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(identify).await.unwrap().status(),
        StatusCode::OK
    );
    let metadata: Option<String> =
        sqlx::query_scalar("SELECT metadata_json FROM media_items WHERE id='id1'")
            .fetch_optional(&pool)
            .await
            .unwrap();
    assert!(metadata.unwrap().contains("603"));
}

#[cfg(feature = "arr")]
#[tokio::test]
async fn rss_sync_fetches_and_records_releases() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed">
  <channel><title>Test</title>
    <item><title>Show.S01E01.1080p</title><link>https://indexer.test/1</link></item>
    <item><title>Show.S01E02.1080p</title><link>https://indexer.test/2</link></item>
  </channel>
</rss>"#;

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api"))
        .respond_with(ResponseTemplate::new(200).set_body_string(FEED))
        .mount(&server)
        .await;

    let (_dir, _pool, app) = app().await;
    let indexer = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/indexers")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(
            r#"{{"name":"feed","kind":"torznab","url":"{}"}}"#,
            server.uri()
        )))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(indexer).await.unwrap().status(),
        StatusCode::CREATED
    );

    let config = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/rss/config")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"interval_minutes":5}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(config).await.unwrap().status(),
        StatusCode::OK
    );

    let sync = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/rss/sync")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(sync).await.unwrap();
    assert_eq!(body_json(res).await["count"], 2);

    let res = app.clone().oneshot(get("/api/v1/rss/sync")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body["last_count"], 2);
    assert_eq!(body["interval_minutes"], 5);

    let res = app.oneshot(get("/api/v1/rss/releases")).await.unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn manual_import_records_multi_episode_file() {
    use std::sync::{Arc, Mutex};
    let (dir, pool, _) = app().await;
    let library = dir.path().join("tv");
    tokio::fs::create_dir_all(&library).await.unwrap();
    let source = dir.path().join("Show.S01E01E02.mkv");
    tokio::fs::write(&source, b"bytes").await.unwrap();

    let mut state = AppState::from_pool(pool.clone()).await.unwrap();
    state.roots = Arc::new(Mutex::new(Roots {
        tv: Some(library),
        ..Default::default()
    }));
    let app = router_with_state(state);

    let import = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/import/manual")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({
                "source": source.to_string_lossy(),
                "kind": "series",
                "title": "Show",
                "season": 1,
                "episodes": [1, 2]
            })
            .to_string(),
        ))
        .unwrap();
    let res = app.oneshot(import).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let rows: Vec<(i64, i64)> =
        sqlx::query_as("SELECT season, episode FROM episodes ORDER BY episode")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(rows, vec![(1, 1), (1, 2)]);
}

#[tokio::test]
async fn hls_audio_track_selection_builds_playlist() {
    let ok = std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    if !ok {
        return;
    }
    let (dir, pool, app) = app().await;
    let media = dir.path().join("two-audio.mkv");
    assert!(
        std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=320x240:d=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=880:duration=2",
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "2:a",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
            ])
            .arg(&media)
            .status()
            .unwrap()
            .success()
    );
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('at1','Movie','Audio Tracks',2024,?,10,'2026-01-01T00:00:00Z')",
    )
    .bind(media.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();

    for audio in ["0", "1"] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/v1/items/at1/master.m3u8?audio={audio}&_={audio}"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
    }
}

#[tokio::test]
async fn api_keys_authenticate_requests() {
    let (_dir, pool, _) = app().await;
    let metrics = onerarrt::web::Metrics::new().unwrap();
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let app = onerarrt::web::router(state, pool.clone(), metrics);

    let create = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/api-keys")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"name":"ci","role":"admin"}"#))
        .unwrap();
    let res = app.clone().oneshot(create).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let key = body_json(res).await["key"].as_str().unwrap().to_string();

    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/version")
                .header("x-api-key", key)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers().get("x-onerarrt-user").unwrap(), "api:ci");
}

#[tokio::test]
async fn an_api_key_bound_to_a_user_acts_as_that_user() {
    let (_dir, pool, _) = app().await;
    let metrics = onerarrt::web::Metrics::new().unwrap();
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let app = onerarrt::web::router(state, pool.clone(), metrics);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/users")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"name":"alice","role":"user"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let user_id = body_json(res).await["id"].as_str().unwrap().to_string();

    // The key asks for admin; the user owns it, so the user's role wins.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/api-keys")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(format!(
                    r#"{{"name":"alice-mcp","role":"admin","user_id":"{user_id}"}}"#
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let created = body_json(res).await;
    assert_eq!(created["role"], "user");
    let key = created["key"].as_str().unwrap().to_string();

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/version")
                .header("x-api-key", &key)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers().get("x-onerarrt-user").unwrap(), "alice");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/whoami")
                .header("x-api-key", &key)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let who = body_json(res).await;
    assert_eq!(who["name"], "alice");
    assert_eq!(who["role"], "user");
    assert_eq!(who["id"], user_id);
    assert_eq!(who["authenticated"], true);

    // A user-owned key keeps the user's limits.
    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/api-keys")
                .header("x-api-key", &key)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_api_key_for_an_unknown_user_is_refused() {
    let (_dir, pool, _) = app().await;
    let metrics = onerarrt::web::Metrics::new().unwrap();
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let app = onerarrt::web::router(state, pool, metrics);

    let res = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/api-keys")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"name":"ghost","user_id":"does-not-exist"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

async fn create_key(app: &Router, body: &str) -> axum::response::Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/api-keys")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn add_genre(app: &Router, key: &str) -> axum::response::Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/items/ro1/genres")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-api-key", key)
                .body(Body::from(r#"{"genres":["Action"]}"#))
                .unwrap(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn a_read_only_api_key_cannot_write() {
    let (_dir, pool, _) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('ro1','Movie','Read Only',2024,'/tmp/ro1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let metrics = onerarrt::web::Metrics::new().unwrap();
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let app = onerarrt::web::router(state, pool.clone(), metrics);

    let res = create_key(&app, r#"{"name":"ro","scope":"read"}"#).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let read_key = body_json(res).await["key"].as_str().unwrap().to_string();

    let res = create_key(&app, r#"{"name":"rw","scope":"read_write"}"#).await;
    assert_eq!(res.status(), StatusCode::CREATED);
    let write_key = body_json(res).await["key"].as_str().unwrap().to_string();

    let res = create_key(&app, r#"{"name":"bad","scope":"everything"}"#).await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let res = add_genre(&app, &read_key).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(body_json(res).await["error"], "read-only API key");

    let res = add_genre(&app, &write_key).await;
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/items")
                .header("x-api-key", &read_key)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn user_management_roles_and_password() {
    let (_dir, _pool, app) = app().await;
    let create = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/users")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"name":"grace","role":"user","password":"supersecret"}"#,
        ))
        .unwrap();
    let res = app.clone().oneshot(create).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let id = body_json(res).await["id"].as_str().unwrap().to_string();

    let res = app.clone().oneshot(get("/api/v1/users")).await.unwrap();
    let users = body_json(res).await;
    assert_eq!(users[0]["name"], "grace");
    assert_eq!(users[0]["has_password"], true);

    let role = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/users/{id}/role"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"role":"admin"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(role).await.unwrap().status(),
        StatusCode::OK
    );

    let delete = Request::builder()
        .method(Method::DELETE)
        .uri(format!("/api/v1/users/{id}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(delete).await.unwrap().status(),
        StatusCode::OK
    );
    let res = app.oneshot(get("/api/v1/users")).await.unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 0);
}

#[cfg(feature = "arr")]
#[tokio::test]
async fn audit_log_and_health_report() {
    let (_dir, _pool, app) = app().await;
    let create = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/requests")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"title":"Audit Movie","kind":"movie","requested_by":"system"}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(create).await.unwrap().status(),
        StatusCode::CREATED
    );

    let res = app.clone().oneshot(get("/api/v1/audit")).await.unwrap();
    let entries = body_json(res).await;
    assert!(
        entries
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["action"] == "request.create")
    );

    let res = app.oneshot(get("/api/v1/debug/health")).await.unwrap();
    assert_eq!(body_json(res).await["database"], true);
}

#[cfg(feature = "arr")]
#[tokio::test]
async fn regrab_dry_run_selects_release() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('rg1','Movie','Regrab Movie',2024,'/tmp/rg1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let regrab = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/items/rg1/regrab")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"dry_run":true}"#))
        .unwrap();
    let res = app.oneshot(regrab).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body["dry_run"], true);
    assert!(body["candidates"].as_u64().unwrap() >= 1);
    assert!(
        body["selected"]["title"]
            .as_str()
            .unwrap()
            .contains("Regrab Movie")
    );
}

#[tokio::test]
async fn per_type_naming_template_is_used_by_import() {
    use std::sync::{Arc, Mutex};
    let (dir, pool, _) = app().await;
    let library = dir.path().join("movies");
    tokio::fs::create_dir_all(&library).await.unwrap();
    let source = dir.path().join("template-input.mkv");
    tokio::fs::write(&source, b"bytes").await.unwrap();

    let mut state = AppState::from_pool(pool.clone()).await.unwrap();
    state.roots = Arc::new(Mutex::new(Roots {
        movies: Some(library.clone()),
        ..Default::default()
    }));
    let app = router_with_state(state);

    let set = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/naming-templates")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"movie_file":"{Movie Title} Custom"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(set).await.unwrap().status(),
        StatusCode::OK
    );

    let import = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/import/manual")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({
                "source": source.to_string_lossy(),
                "title": "Template Movie",
                "kind": "movie"
            })
            .to_string(),
        ))
        .unwrap();
    let res = app.clone().oneshot(import).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let destination = body_json(res).await["destination"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(destination.contains("Custom"), "destination: {destination}");

    let reset = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/naming-templates")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"movie_file":"{Movie Title} ({Release Year}) [{Quality Full}]"}"#,
        ))
        .unwrap();
    app.oneshot(reset).await.unwrap();
}

#[cfg(feature = "arr")]
#[tokio::test]
async fn season_and_episode_requests_round_trip() {
    let (_dir, pool, app) = app().await;
    let create = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/requests")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"title":"Season Show","kind":"series","season":2,"episode":5,"requested_by":"eve"}"#,
        ))
        .unwrap();
    let res = app.clone().oneshot(create).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let body = body_json(res).await;
    assert_eq!(body["season"], 2);
    assert_eq!(body["episode"], 5);

    let seerr = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/request")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"title":"Seerr Show","mediaType":"tv","season":3,"episode":7}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(seerr).await.unwrap().status(),
        StatusCode::CREATED
    );

    let res = app.clone().oneshot(get("/api/v1/request")).await.unwrap();
    let results = body_json(res).await;
    assert_eq!(results["results"][0]["media"]["season"], 3);
    assert_eq!(results["results"][0]["media"]["episode"], 7);

    let stored: (Option<i64>, Option<i64>) =
        sqlx::query_as("SELECT season, episode FROM requests WHERE title='Season Show'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, (Some(2), Some(5)));
}

#[cfg(feature = "arr")]
#[tokio::test]
async fn generic_rss_feed_sync_records_releases() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let feed = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>t</title>
<item><title>Generic.Release.1080p</title><link>https://example/1</link></item>
</channel></rss>"#;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/feed.xml"))
        .respond_with(ResponseTemplate::new(200).set_body_string(feed))
        .mount(&server)
        .await;

    let (_dir, _pool, app) = app().await;
    let add = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/rss/feeds")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(
            r#"{{"name":"generic","url":"{}/feed.xml"}}"#,
            server.uri()
        )))
        .unwrap();
    let res = app.clone().oneshot(add).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let id = body_json(res).await["id"].as_i64().unwrap();

    let sync = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/rss/feeds/{id}/sync"))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(sync).await.unwrap();
    assert_eq!(body_json(res).await["count"], 1);

    let res = app.oneshot(get("/api/v1/rss/releases")).await.unwrap();
    assert_eq!(body_json(res).await[0]["title"], "Generic.Release.1080p");
}

#[cfg(feature = "arr")]
#[tokio::test]
async fn push_to_external_arr_target() {
    use wiremock::matchers::{body_string_contains, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v3/release/push"))
        .and(header("X-Api-Key", "secret"))
        .and(body_string_contains("Push Movie"))
        .respond_with(ResponseTemplate::new(200).set_body_string("ok"))
        .mount(&server)
        .await;

    let (_dir, _pool, app) = app().await;
    let target = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/push/targets")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(format!(
            r#"{{"name":"legacy","url":"{}/api/v3/release/push","api_key":"secret"}}"#,
            server.uri()
        )))
        .unwrap();
    let res = app.clone().oneshot(target).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let id = body_json(res).await["id"].as_i64().unwrap();

    let push = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/push")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({
                "target_id": id,
                "title": "Push Movie 1080p",
                "download_url": "magnet:?xt=urn:btih:abc"
            })
            .to_string(),
        ))
        .unwrap();
    let res = app.oneshot(push).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body["ok"], true);
    assert_eq!(body["status"], 200);
}

#[tokio::test]
async fn scheduled_tasks_support_multiple_kinds() {
    let (_dir, _pool, app) = app().await;
    let add = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/scheduled-tasks")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"name":"rss sync","kind":"rss","interval_seconds":60}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(add).await.unwrap().status(),
        StatusCode::CREATED
    );
    let res = app.oneshot(get("/api/v1/scheduled-tasks")).await.unwrap();
    let body = body_json(res).await;
    assert_eq!(body[0]["kind"], "rss");
    assert_eq!(body[0]["interval_seconds"], 60);
}

#[tokio::test]
async fn subtitle_burn_in_builds_playlist() {
    let ok = std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    if !ok {
        return;
    }
    let (dir, pool, app) = app().await;
    let media = dir.path().join("burn.mkv");
    assert!(
        std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=320x240:d=2",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&media)
            .status()
            .unwrap()
            .success()
    );
    tokio::fs::write(
        dir.path().join("burn.en.srt"),
        b"1\n00:00:00,000 --> 00:00:01,000\nburned\n",
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('bi1','Movie','Burn Movie',2024,?,10,'2026-01-01T00:00:00Z')",
    )
    .bind(media.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();

    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/items/bi1/master.m3u8?subtitle=burn&_=1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn intro_endpoint_returns_null_without_chapters() {
    let (_dir, pool, app) = app().await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('in1','Movie','Intro Movie',2024,'/tmp/missing-intro.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let res = app.oneshot(get("/api/v1/items/in1/intro")).await.unwrap();
    let body = body_json(res).await;
    assert!(body["start_seconds"].is_null());
}

#[tokio::test]
async fn legacy_importers_read_sonarr_and_prowlarr_exports() {
    let (dir, pool, _app) = app().await;
    let sonarr = dir.path().join("sonarr.json");
    tokio::fs::write(
        &sonarr,
        r#"[{"id":1,"title":"Legacy Show","year":2020,"tvdbId":81189,"path":"/tv/Legacy Show"}]"#,
    )
    .await
    .unwrap();
    let summary = onerarrt::import::legacy::import(
        &pool,
        onerarrt::import::legacy::LegacyKind::Sonarr,
        &sonarr,
    )
    .await
    .unwrap();
    assert_eq!(summary.items, 1);
    let kind: String = sqlx::query_scalar("SELECT kind FROM media_items WHERE title='Legacy Show'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kind, "Series");

    let prowlarr = dir.path().join("prowlarr.json");
    tokio::fs::write(
        &prowlarr,
        r#"[{"name":"legacy-indexer","implementation":"Torznab","fields":[{"name":"baseUrl","value":"http://indexer.test"}]}]"#,
    )
    .await
    .unwrap();
    let summary = onerarrt::import::legacy::import(
        &pool,
        onerarrt::import::legacy::LegacyKind::Prowlarr,
        &prowlarr,
    )
    .await
    .unwrap();
    assert_eq!(summary.indexers, 1);
    let name: String = sqlx::query_scalar("SELECT name FROM indexers LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(name, "legacy-indexer");
}

async fn legacy_db(path: &std::path::Path) -> SqlitePool {
    use sqlx::sqlite::SqliteConnectOptions;
    use sqlx::sqlite::SqlitePoolOptions;
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true);
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap()
}

#[tokio::test]
async fn legacy_sqlite_import_reads_sonarr_items_and_profiles() {
    let (dir, pool, _app) = app().await;
    let file = dir.path().join("sonarr.db");
    let legacy = legacy_db(&file).await;
    sqlx::query("CREATE TABLE Series (Title TEXT, Year INTEGER, Path TEXT)")
        .execute(&legacy)
        .await
        .unwrap();
    sqlx::query("INSERT INTO Series VALUES ('Legacy Show', 2020, '/tv/Legacy Show')")
        .execute(&legacy)
        .await
        .unwrap();
    sqlx::query("CREATE TABLE QualityDefinitions (Quality INTEGER, Title TEXT)")
        .execute(&legacy)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO QualityDefinitions VALUES (1,'SDTV'),(8,'WEBDL-480p'),(4,'HDTV-720p'),(3,'WEBDL-1080p'),(18,'WEBDL-2160p')",
    )
    .execute(&legacy)
    .await
    .unwrap();
    sqlx::query("CREATE TABLE QualityProfiles (Name TEXT, Items TEXT)")
        .execute(&legacy)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO QualityProfiles VALUES ('Legacy HD', '[{"quality":1,"items":[],"allowed":true},{"quality":8,"items":[],"allowed":true},{"quality":4,"items":[],"allowed":false},{"id":1000,"name":"WEB 1080p","items":[{"quality":3,"items":[],"allowed":true}],"allowed":true},{"quality":18,"items":[],"allowed":false}]')"#,
    )
    .execute(&legacy)
    .await
    .unwrap();
    sqlx::query("CREATE TABLE CustomFormats (Name TEXT)")
        .execute(&legacy)
        .await
        .unwrap();
    sqlx::query("INSERT INTO CustomFormats VALUES ('x265')")
        .execute(&legacy)
        .await
        .unwrap();
    legacy.close().await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let summary = onerarrt::import::legacy::import(
        &pool,
        onerarrt::import::legacy::LegacyKind::Sonarr,
        &file,
    )
    .await
    .unwrap();
    assert_eq!(summary.items, 1);
    assert_eq!(summary.profiles, 1);
    assert_eq!(summary.custom_formats, 1);

    let kind: String = sqlx::query_scalar("SELECT kind FROM media_items WHERE title='Legacy Show'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kind, "Series");
    let body: String =
        sqlx::query_scalar("SELECT body FROM profiles WHERE name='Sonarr: Legacy HD'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(body.contains("allowed = [\"480p\", \"1080p\"]"));
}

#[tokio::test]
async fn legacy_sqlite_import_reads_prowlarr_and_jellyfin() {
    let (dir, pool, _app) = app().await;

    let prowlarr_file = dir.path().join("prowlarr.db");
    let prowlarr = legacy_db(&prowlarr_file).await;
    sqlx::query("CREATE TABLE Indexers (Name TEXT, Implementation TEXT, Settings TEXT)")
        .execute(&prowlarr)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO Indexers VALUES ('legacy-indexer', 'Torznab', '{"baseUrl":"http://indexer.test"}')"#,
    )
    .execute(&prowlarr)
    .await
    .unwrap();
    sqlx::query(
        r#"INSERT INTO Indexers VALUES ('no-base-url', 'Cardigann', '{"definitionFile":"example"}')"#,
    )
    .execute(&prowlarr)
    .await
    .unwrap();
    prowlarr.close().await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let summary = onerarrt::import::legacy::import(
        &pool,
        onerarrt::import::legacy::LegacyKind::Prowlarr,
        &prowlarr_file,
    )
    .await
    .unwrap();
    assert_eq!(summary.indexers, 1);
    assert_eq!(summary.skipped, 1);

    let path = "/media/jellyfin-movie.mkv";
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('jf1','Movie','Jellyfin Movie',2021,?,10,'2026-01-01T00:00:00Z')",
    )
    .bind(path)
    .execute(&pool)
    .await
    .unwrap();

    let jellyfin_file = dir.path().join("jellyfin.db");
    let jellyfin = legacy_db(&jellyfin_file).await;
    sqlx::query("CREATE TABLE Users (Id TEXT, Username TEXT)")
        .execute(&jellyfin)
        .await
        .unwrap();
    sqlx::query("INSERT INTO Users VALUES ('user-1', 'alice')")
        .execute(&jellyfin)
        .await
        .unwrap();
    sqlx::query("CREATE TABLE TypedBaseItems (guid TEXT, Path TEXT)")
        .execute(&jellyfin)
        .await
        .unwrap();
    sqlx::query("INSERT INTO TypedBaseItems VALUES ('guid-1', ?)")
        .bind(path)
        .execute(&jellyfin)
        .await
        .unwrap();
    sqlx::query(
        "CREATE TABLE UserDatas (ItemId TEXT, PlaybackPositionTicks INTEGER, Played INTEGER)",
    )
    .execute(&jellyfin)
    .await
    .unwrap();
    sqlx::query("INSERT INTO UserDatas VALUES ('guid-1', 300000000, 1)")
        .execute(&jellyfin)
        .await
        .unwrap();
    jellyfin.close().await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let summary = onerarrt::import::legacy::import(
        &pool,
        onerarrt::import::legacy::LegacyKind::Jellyfin,
        &jellyfin_file,
    )
    .await
    .unwrap();
    assert_eq!(summary.users, 1);
    assert_eq!(summary.watched, 1);

    let (seconds, watched): (f64, i64) =
        sqlx::query_as("SELECT position_seconds, watched FROM playback_state WHERE item_id='jf1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!((seconds - 30.0).abs() < 0.01);
    assert_eq!(watched, 1);
}

#[tokio::test]
async fn legacy_sqlite_import_reads_radarr_metadata_join() {
    let (dir, pool, _app) = app().await;
    let file = dir.path().join("radarr.db");
    let legacy = legacy_db(&file).await;
    sqlx::query("CREATE TABLE Movies (Id INTEGER, Path TEXT, MovieMetadataId INTEGER)")
        .execute(&legacy)
        .await
        .unwrap();
    sqlx::query(
        "CREATE TABLE MovieMetadata (Id INTEGER, TmdbId INTEGER, Title TEXT, Year INTEGER)",
    )
    .execute(&legacy)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO Movies VALUES (1, '/films/Joined Movie (2022)', 10); INSERT INTO MovieMetadata VALUES (10, 42, 'Joined Movie', 2022)",
    )
    .execute(&legacy)
    .await
    .unwrap();
    sqlx::query("CREATE TABLE QualityDefinitions (Quality INTEGER, Title TEXT)")
        .execute(&legacy)
        .await
        .unwrap();
    sqlx::query("INSERT INTO QualityDefinitions VALUES (4,'HDTV-720p'),(3,'WEBDL-1080p')")
        .execute(&legacy)
        .await
        .unwrap();
    sqlx::query("CREATE TABLE QualityProfiles (Name TEXT, Items TEXT)")
        .execute(&legacy)
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO QualityProfiles VALUES ('HD 720p', '[{"quality":4,"items":[],"allowed":true},{"quality":3,"items":[],"allowed":false}]')"#,
    )
    .execute(&legacy)
    .await
    .unwrap();
    legacy.close().await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let summary = onerarrt::import::legacy::import(
        &pool,
        onerarrt::import::legacy::LegacyKind::Radarr,
        &file,
    )
    .await
    .unwrap();
    assert_eq!(summary.items, 1);
    assert_eq!(summary.profiles, 1);

    let (kind, title, year): (String, String, i64) =
        sqlx::query_as("SELECT kind, title, year FROM media_items LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(kind, "Movie");
    assert_eq!(title, "Joined Movie");
    assert_eq!(year, 2022);
    let body: String = sqlx::query_scalar("SELECT body FROM profiles WHERE name='Radarr: HD 720p'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(body.contains("allowed = [\"720p\"]"));
}

#[tokio::test]
async fn legacy_jellyfin_import_keeps_local_user_on_name_collision() {
    let (dir, pool, _app) = app().await;
    sqlx::query(
        "INSERT INTO users (id, name, role, auth_source) VALUES ('local-1', 'bob', 'admin', 'proxy')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let file = dir.path().join("jellyfin-collision.json");
    tokio::fs::write(
        &file,
        r#"{"users":[{"id":"jf-1","name":"bob"}],"userData":[]}"#,
    )
    .await
    .unwrap();
    let summary = onerarrt::import::legacy::import(
        &pool,
        onerarrt::import::legacy::LegacyKind::Jellyfin,
        &file,
    )
    .await
    .unwrap();
    assert_eq!(summary.users, 1);

    let rows: Vec<(String, String)> = sqlx::query_as("SELECT id, auth_source FROM users")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(rows, vec![("local-1".to_string(), "jellyfin".to_string())]);
}

#[tokio::test]
async fn legacy_import_brings_credentials_and_settings() {
    let (dir, pool, _app) = app().await;
    let file = dir.path().join("radarr.db");
    let legacy = legacy_db(&file).await;
    for sql in [
        "CREATE TABLE Movies (Title TEXT, Year INTEGER, Path TEXT)",
        "CREATE TABLE DownloadClients (Name TEXT, Implementation TEXT, Settings TEXT)",
        r#"INSERT INTO DownloadClients VALUES ('qBittorrent', 'QBittorrent', '{"host":"qbit","port":8080,"username":"admin","password":"pw","movieCategory":"radarr"}')"#,
        r#"INSERT INTO DownloadClients VALUES ('Flood', 'Flood', '{"host":"flood"}')"#,
        "CREATE TABLE RootFolders (Id INTEGER, Path TEXT)",
        "INSERT INTO RootFolders VALUES (1, '/data/movies/')",
    ] {
        sqlx::query(sql).execute(&legacy).await.unwrap();
    }
    legacy.close().await;

    let summary = onerarrt::import::legacy::import(
        &pool,
        onerarrt::import::legacy::LegacyKind::Radarr,
        &file,
    )
    .await
    .unwrap();
    assert_eq!(summary.download_clients, 1);
    assert_eq!(summary.root_folders, 1);
    assert_eq!(summary.skipped, 1);
    let (url, password, category): (String, String, String) = sqlx::query_as(
        "SELECT url, password, category FROM download_clients WHERE name='Radarr: qBittorrent'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (url.as_str(), password.as_str(), category.as_str()),
        ("http://qbit:8080", "pw", "radarr")
    );
    let root: String = sqlx::query_scalar("SELECT path FROM library_roots WHERE kind='movies'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(root, "/data/movies");

    let prowlarr_file = dir.path().join("prowlarr.db");
    let prowlarr = legacy_db(&prowlarr_file).await;
    for sql in [
        "CREATE TABLE Indexers (Name TEXT, Implementation TEXT, Settings TEXT)",
        r#"INSERT INTO Indexers VALUES ('keyed', 'Torznab', '{"baseUrl":"http://indexer.test","apiKey":"idx-key"}')"#,
    ] {
        sqlx::query(sql).execute(&prowlarr).await.unwrap();
    }
    prowlarr.close().await;
    onerarrt::import::legacy::import(
        &pool,
        onerarrt::import::legacy::LegacyKind::Prowlarr,
        &prowlarr_file,
    )
    .await
    .unwrap();
    let key: String = sqlx::query_scalar("SELECT api_key FROM indexers WHERE name='keyed'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(key, "idx-key");

    let xml = dir.path().join("Jellyfin.Plugin.Tmdb.xml");
    tokio::fs::write(
        &xml,
        "<?xml version=\"1.0\"?><PluginConfiguration><TmdbApiKey>tmdb-key</TmdbApiKey></PluginConfiguration>",
    )
    .await
    .unwrap();
    let summary = onerarrt::import::legacy::import(
        &pool,
        onerarrt::import::legacy::LegacyKind::Jellyfin,
        &xml,
    )
    .await
    .unwrap();
    assert_eq!(summary.settings, 1);
    let value: String = sqlx::query_scalar("SELECT value FROM settings WHERE key='tmdb_api_key'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(value, "tmdb-key");
}
