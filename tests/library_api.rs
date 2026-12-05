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
