#![cfg(feature = "media")]
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use onerarrt::api::{AppState, router_with_state};
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db::{self, SqlitePool};
use onerarrt::media::metadata::{MetadataCache, TmdbProvider};
use tempfile::TempDir;
use tower::ServiceExt;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const SEARCH_MOVIE_JSON: &str = r#"{
    "page": 1,
    "results": [
        {
            "id": 603,
            "title": "The Matrix",
            "original_title": "The Matrix",
            "release_date": "1998-03-31",
            "overview": "A hacker learns the truth.",
            "poster_path": "/poster.jpg",
            "backdrop_path": "/backdrop.jpg",
            "vote_average": 8.2
        }
    ],
    "total_results": 1,
    "total_pages": 1
}"#;

const SEARCH_EMPTY_JSON: &str = r#"{
    "page": 1,
    "results": [],
    "total_results": 0,
    "total_pages": 0
}"#;

async fn test_pool() -> (TempDir, SqlitePool) {
    let directory = TempDir::new().unwrap();
    let config = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: directory.path().join("metadata-api.db"),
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

async fn app_with(pool: &SqlitePool, base_url: Option<&str>) -> Router {
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    if let Some(url) = base_url {
        let provider = TmdbProvider::with_base_url("test-key", url)
            .unwrap()
            .with_cache(MetadataCache::new(pool.clone()));
        state.set_tmdb(Some(Arc::new(provider)));
    }
    router_with_state(state)
}

async fn mount_searches(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/search/movie"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(SEARCH_MOVIE_JSON, "application/json"),
        )
        .mount(server)
        .await;

    Mock::given(method("GET"))
        .and(path("/search/tv"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(SEARCH_EMPTY_JSON, "application/json"),
        )
        .mount(server)
        .await;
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

async fn match_filename(app: &Router, filename: &str) -> serde_json::Value {
    let response = app
        .clone()
        .oneshot(json_request(
            Method::POST,
            "/api/v1/metadata/match",
            serde_json::json!({ "filename": filename }),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    body_json(response).await
}

#[tokio::test]
async fn movie_search_returns_candidates() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;
    mount_searches(&server).await;

    let app = app_with(&pool, Some(&server.uri())).await;
    let response = app
        .oneshot(get("/api/v1/metadata/movie/search?q=The%20Matrix"))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let results = body.as_array().expect("search returns an array");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["title"], "The Matrix");
    assert_eq!(results[0]["ids"]["tmdb"], 603);
    assert_eq!(results[0]["year"], 1998);
}

#[tokio::test]
async fn search_without_api_key_returns_503() {
    let (_directory, pool) = test_pool().await;
    let app = app_with(&pool, None).await;

    let response = app
        .oneshot(get("/api/v1/metadata/movie/search?q=The%20Matrix"))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = body_json(response).await;
    let message = body["error"].as_str().expect("error message");
    assert!(message.contains("Settings"), "got: {message}");
}

#[tokio::test]
async fn match_persists_needs_confirmation() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;
    mount_searches(&server).await;

    let app = app_with(&pool, Some(&server.uri())).await;
    let body = match_filename(&app, "The Matrix (1999)").await;

    let confirmations = body["needs_confirmation"]
        .as_array()
        .expect("needs_confirmation array");
    assert_eq!(confirmations.len(), 1);
    let item = &confirmations[0];
    assert_eq!(item["filename"], "The Matrix (1999)");
    assert_eq!(item["kind"], "movie");
    assert_eq!(item["best"]["candidate"]["ids"]["tmdb"], 603);
    let confidence = item["confidence"].as_f64().unwrap();
    assert!(
        (0.6..0.9).contains(&confidence),
        "confidence {confidence} outside confirmation band"
    );
    let id = item["id"].as_i64().expect("persisted id");

    let listed = app
        .clone()
        .oneshot(get("/api/v1/confirmations"))
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    let listed = body_json(listed).await;
    let rows = listed.as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], id);
    assert_eq!(rows[0]["filename"], "The Matrix (1999)");
    assert_eq!(rows[0]["kind"], "movie");

    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM confirmations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count.0, 1);
}

#[tokio::test]
async fn accept_and_delete_confirmations() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;
    mount_searches(&server).await;

    let app = app_with(&pool, Some(&server.uri())).await;
    let first = match_filename(&app, "The Matrix (1999)").await;
    let first_id = first["needs_confirmation"][0]["id"].as_i64().unwrap();
    let second = match_filename(&app, "The Matrix (1999)").await;
    let second_id = second["needs_confirmation"][0]["id"].as_i64().unwrap();

    let accepted = app
        .clone()
        .oneshot(json_request(
            Method::POST,
            &format!("/api/v1/confirmations/{first_id}/accept"),
            serde_json::json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(accepted.status(), StatusCode::OK);
    let accepted = body_json(accepted).await;
    assert_eq!(accepted["id"], first_id);

    let listed = app
        .clone()
        .oneshot(get("/api/v1/confirmations"))
        .await
        .unwrap();
    let listed = body_json(listed).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);

    let deleted = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri(format!("/api/v1/confirmations/{second_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(deleted.status(), StatusCode::OK);

    let listed = app
        .clone()
        .oneshot(get("/api/v1/confirmations"))
        .await
        .unwrap();
    assert_eq!(body_json(listed).await.as_array().unwrap().len(), 0);

    let missing = app
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/api/v1/confirmations/99999")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn find_by_imdb_id() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/find/tt0133093"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"movie_results":[{"id":603,"title":"The Matrix","release_date":"1999-03-31"}],"tv_results":[]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    let (_dir, pool) = test_pool().await;
    let app = app_with(&pool, Some(&server.uri())).await;
    let res = app
        .oneshot(get("/api/v1/metadata/find?imdb=tt0133093"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body[0]["title"], "The Matrix");
}

#[tokio::test]
async fn image_proxy_serves_allowed_image() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/poster.jpg"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(b"image-bytes", "image/jpeg"))
        .mount(&server)
        .await;
    unsafe {
        std::env::set_var("ONERARRT_IMAGE_PROXY_ALLOW", server.uri());
    }
    let (_dir, pool) = test_pool().await;
    let app = app_with(&pool, None).await;
    let image_url = format!("{}/poster.jpg", server.uri());
    let encoded = image_url.replace(':', "%3A").replace('/', "%2F");
    let res = app
        .oneshot(get(&format!("/api/v1/images?url={encoded}")))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers().get("content-type").unwrap(), "image/jpeg");
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    assert_eq!(&bytes[..], b"image-bytes");
    unsafe {
        std::env::remove_var("ONERARRT_IMAGE_PROXY_ALLOW");
    }
}

#[tokio::test]
async fn discover_trending_movies() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/trending/movie/week"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"results":[{"id":603,"title":"The Matrix","release_date":"1999-03-31"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    let (_dir, pool) = test_pool().await;
    let app = app_with(&pool, Some(&server.uri())).await;
    let res = app
        .oneshot(get("/api/v1/discover?kind=movie&list=trending"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body[0]["title"], "The Matrix");
}

#[tokio::test]
async fn tvdb_search_provider() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v4/login"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(r#"{"data":{"token":"tok"}}"#, "application/json"),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v4/search"))
        .and(wiremock::matchers::header("authorization", "Bearer tok"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"data":[{"tvdb_id":"121361","name":"\u30b2\u30fc\u30e0\u30fb\u30aa\u30d6\u30fb\u30b9\u30ed\u30fc\u30f3\u30ba","translations":{"eng":"Game of Thrones"},"year":"2011"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    unsafe {
        std::env::set_var("ONERARRT_TVDB_BASE_URL", server.uri());
    }
    let (_dir, pool) = test_pool().await;
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    state.set_tvdb(Some(Arc::new(onerarrt::media::tvdb::TvdbProvider::new(
        "test-key",
    ))));
    let app = router_with_state(state);
    let res = app
        .oneshot(get("/api/v1/metadata/tvdb/search?q=thrones"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    // TVDB names the series in Japanese; matching needs the English title.
    assert_eq!(body[0]["title"], "Game of Thrones");
    assert_eq!(body[0]["ids"]["tvdb"], 121361);
    unsafe {
        std::env::remove_var("ONERARRT_TVDB_BASE_URL");
    }
}

#[tokio::test]
async fn item_poster_is_looked_up_once_then_served_from_the_saved_match() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search/movie"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(SEARCH_MOVIE_JSON, "application/json"),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/w342/poster.jpg"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("JPEG", "image/jpeg"))
        .expect(2)
        .mount(&server)
        .await;
    // Year matches SEARCH_MOVIE_JSON's 1998 so this scores as a confident auto-match,
    // not a needs-confirmation one (see `ambiguous_match_...` for that case).
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime)
         VALUES ('m1', 'Movie', 'The Matrix (1998)', NULL, '/movies/The Matrix (1998)/The Matrix (1998).mkv', 1, '2024-01-01')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let provider = TmdbProvider::with_base_url("test-key", server.uri())
        .unwrap()
        .with_image_base(server.uri());
    state.set_tmdb(Some(Arc::new(provider)));
    let app = router_with_state(state);

    for _ in 0..2 {
        let response = app
            .clone()
            .oneshot(get("/api/v1/items/m1/poster"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(&bytes[..], b"JPEG");
    }
    let saved: String = sqlx::query_scalar("SELECT metadata_json FROM media_items WHERE id = 'm1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved["tmdb_id"], 603);
}

#[tokio::test]
async fn item_backdrop_shares_the_poster_endpoint_s_saved_match() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search/movie"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(SEARCH_MOVIE_JSON, "application/json"),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/w780/backdrop.jpg"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("JPEG", "image/jpeg"))
        .expect(1)
        .mount(&server)
        .await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime)
         VALUES ('m1', 'Movie', 'The Matrix (1998)', NULL, '/movies/The Matrix (1998)/The Matrix (1998).mkv', 1, '2024-01-01')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let provider = TmdbProvider::with_base_url("test-key", server.uri())
        .unwrap()
        .with_image_base(server.uri());
    state.set_tmdb(Some(Arc::new(provider)));
    let app = router_with_state(state);

    // One TMDB search serves both the poster and the backdrop: the lookup is shared.
    let response = app
        .clone()
        .oneshot(get("/api/v1/items/m1/backdrop"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(&bytes[..], b"JPEG");

    let saved: String = sqlx::query_scalar("SELECT metadata_json FROM media_items WHERE id = 'm1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert!(
        saved["poster_url"]
            .as_str()
            .unwrap()
            .ends_with("/poster.jpg")
    );
    assert!(
        saved["backdrop_url"]
            .as_str()
            .unwrap()
            .ends_with("/backdrop.jpg")
    );
}

#[tokio::test]
async fn episodes_lists_what_tmdb_has_with_the_on_disk_flag() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search/tv"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"results":[{"id":100,"name":"My Show","first_air_date":"2020-01-01"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/tv/100"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"id":100,"name":"My Show","seasons":[{"season_number":1,"episode_count":2}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/tv/100/season/1"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"season_number":1,"episodes":[
                {"id":1,"episode_number":1,"name":"Pilot","air_date":"2020-01-01"},
                {"id":2,"episode_number":2,"name":"Second","air_date":"2020-01-08"}
            ]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime)
         VALUES ('e1', 'series', 'My Show - S01E01 - Pilot', NULL,
                 '/tv/My Show/Season 01/My Show - S01E01 - Pilot.mkv', 1, '2024-01-01')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO episodes (id, series_id, season, episode, title, path)
         VALUES ('ep1', 'series1', 1, 1, 'My Show - S01E01 - Pilot',
                 '/tv/My Show/Season 01/My Show - S01E01 - Pilot.mkv')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let provider = TmdbProvider::with_base_url("test-key", server.uri())
        .unwrap()
        .with_cache(MetadataCache::new(pool.clone()));
    *state.tmdb.write().unwrap() = Some(Arc::new(provider));
    let app = router_with_state(state);

    let response = app.oneshot(get("/api/v1/items/e1/episodes")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["tmdb_id"], 100);
    assert_eq!(body["seasons"][0]["season_number"], 1);
    let episodes = body["seasons"][0]["episodes"].as_array().unwrap();
    assert_eq!(episodes.len(), 2);
    assert_eq!(episodes[0]["episode_number"], 1);
    assert_eq!(episodes[0]["name"], "Pilot");
    assert_eq!(episodes[0]["on_disk"], true);
    assert_eq!(episodes[0]["size"], 1);
    assert_eq!(episodes[1]["episode_number"], 2);
    assert_eq!(episodes[1]["name"], "Second");
    assert_eq!(episodes[1]["on_disk"], false);
    assert!(episodes[1]["size"].is_null());
    // The on-disk file also gets a readable tile title instead of the release name.
    let title: Option<String> =
        sqlx::query_scalar("SELECT display_title FROM media_items WHERE id = 'e1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(title.as_deref(), Some("My Show · S01E01 · Pilot"));
}

#[tokio::test]
async fn episodes_match_the_series_by_year_even_when_tmdb_puts_another_first() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search/tv"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"results":[
                {"id":799,"name":"Sherlock Holmes","first_air_date":"1984-04-24"},
                {"id":6560,"name":"Sherlock Holmes","first_air_date":"1954-10-18"}
            ]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/tv/6560"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"id":6560,"name":"Sherlock Holmes","seasons":[{"season_number":1,"episode_count":1}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/tv/6560/season/1"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"season_number":1,"episodes":[
                {"id":1,"episode_number":1,"name":"The Case of the Cunningham Heritage","air_date":"1954-10-18"}
            ]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    let path = "/tv/Sherlock Holmes (1954)/Season 01/Sherlock Holmes - S01E01 - The Case of the Cunningham Heritage.mp4";
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime)
         VALUES ('e1', 'series', 'Sherlock Holmes - S01E01 - The Case of the Cunningham Heritage', NULL, ?, 1, '2024-01-01')",
    )
    .bind(path)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO episodes (id, series_id, season, episode, title, path)
         VALUES ('ep1', 'series1', 1, 1, 'Sherlock Holmes - S01E01 - The Case of the Cunningham Heritage', ?)",
    )
    .bind(path)
    .execute(&pool)
    .await
    .unwrap();

    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let provider = TmdbProvider::with_base_url("test-key", server.uri())
        .unwrap()
        .with_cache(MetadataCache::new(pool.clone()));
    *state.tmdb.write().unwrap() = Some(Arc::new(provider));
    let app = router_with_state(state);

    let response = app.oneshot(get("/api/v1/items/e1/episodes")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["tmdb_id"], 6560);
    assert_eq!(
        body["seasons"][0]["episodes"][0]["name"],
        "The Case of the Cunningham Heritage"
    );
}

#[tokio::test]
async fn a_private_language_does_not_freeze_the_shared_tile_titles() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search/tv"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"results":[{"id":100,"name":"My Show","first_air_date":"2020-01-01"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/tv/100"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"id":100,"name":"My Show","seasons":[{"season_number":1,"episode_count":1}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/tv/100/season/1"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"season_number":1,"episodes":[{"id":1,"episode_number":1,"name":"Pilot"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime)
         VALUES ('e1', 'series', 'My Show - S01E01 - Pilot', NULL,
                 '/tv/My Show/Season 01/My Show - S01E01 - Pilot.mkv', 1, '2024-01-01')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO episodes (id, series_id, season, episode, title, path)
         VALUES ('ep1', 'series1', 1, 1, 'My Show - S01E01 - Pilot',
                 '/tv/My Show/Season 01/My Show - S01E01 - Pilot.mkv')",
    )
    .execute(&pool)
    .await
    .unwrap();
    // The interface is French, but this viewer reads metadata in English.
    sqlx::query("INSERT INTO settings (key, value) VALUES ('ui_language', 'fr')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO user_player_settings (user_id, metadata_language) VALUES ('default', 'en')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let provider = TmdbProvider::with_base_url("test-key", server.uri())
        .unwrap()
        .with_cache(MetadataCache::new(pool.clone()));
    *state.tmdb.write().unwrap() = Some(Arc::new(provider));
    let app = router_with_state(state);

    let response = app.oneshot(get("/api/v1/items/e1/episodes")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["seasons"][0]["episodes"][0]["name"], "Pilot");
    // Keeping the release name beats showing one viewer's language to all the others.
    let title: Option<String> =
        sqlx::query_scalar("SELECT display_title FROM media_items WHERE id = 'e1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(title, None);
}

#[tokio::test]
async fn episode_details_carry_the_tmdb_review_and_the_guest_cast() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search/tv"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"results":[{"id":100,"name":"My Show","first_air_date":"2020-01-01"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/tv/100"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"id":100,"name":"My Show","seasons":[{"season_number":1,"episode_count":2}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/tv/100/season/1"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"season_number":1,"name":"Season One","episodes":[
                {"id":1,"episode_number":1,"name":"Pilot","overview":"It begins.",
                 "air_date":"2020-01-01","runtime":52,"still_path":"/still.jpg",
                 "vote_average":8.1}
            ]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/tv/100/season/1/episode/1/credits"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"cast":[{"name":"Jane Doe","character":"Captain","order":0}],
                "crew":[{"name":"Sam Writer","job":"Writer"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime)
         VALUES ('ep1', 'series', 'My Show - S01E01 - Pilot', NULL,
                 '/tv/My Show/Season 01/My Show - S01E01 - Pilot.mkv', 1024, '2024-01-01')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO episodes (id, series_id, season, episode, title, path)
         VALUES ('ep1', 'series1', 1, 1, 'My Show - S01E01 - Pilot',
                 '/tv/My Show/Season 01/My Show - S01E01 - Pilot.mkv')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let provider = TmdbProvider::with_base_url("test-key", server.uri())
        .unwrap()
        .with_image_base(server.uri())
        .with_cache(MetadataCache::new(pool.clone()));
    *state.tmdb.write().unwrap() = Some(Arc::new(provider));
    let app = router_with_state(state);

    let response = app
        .oneshot(get("/api/v1/items/ep1/episode-details"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["tmdb_id"], 100);
    assert_eq!(body["series_title"], "My Show");
    assert_eq!(body["season"], 1);
    assert_eq!(body["episode"], 1);
    assert_eq!(body["name"], "Pilot");
    assert_eq!(body["overview"], "It begins.");
    assert_eq!(body["runtime_minutes"], 52);
    assert_eq!(body["vote_average"].as_f64().unwrap().round(), 8.0);
    assert_eq!(body["size"], 1024);
    assert!(body["still_url"].as_str().unwrap().ends_with("/still.jpg"));
    assert_eq!(body["cast"][0]["name"], "Jane Doe");
    assert_eq!(body["cast"][0]["role"], "Captain");
    assert_eq!(body["crew"][0]["name"], "Sam Writer");
}

#[tokio::test]
async fn ambiguous_match_waits_for_identify_then_serves_the_chosen_candidate() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;
    // The query's year (1999, from the filename) does not match the candidate's
    // (1998), so the score lands in the confirmation band rather than auto-matching.
    Mock::given(method("GET"))
        .and(path("/search/movie"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(SEARCH_MOVIE_JSON, "application/json"),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/w342/poster.jpg"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("JPEG", "image/jpeg"))
        .mount(&server)
        .await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime)
         VALUES ('m1', 'Movie', 'The Matrix (1999)', NULL, '/movies/The Matrix (1999)/The Matrix (1999).mkv', 1, '2024-01-01')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let provider = TmdbProvider::with_base_url("test-key", server.uri())
        .unwrap()
        .with_image_base(server.uri());
    state.set_tmdb(Some(Arc::new(provider)));
    let app = router_with_state(state);

    let poster = app
        .clone()
        .oneshot(get("/api/v1/items/m1/poster"))
        .await
        .unwrap();
    assert_eq!(poster.status(), StatusCode::NOT_FOUND);

    let saved: String = sqlx::query_scalar("SELECT metadata_json FROM media_items WHERE id = 'm1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved["match_status"], "needs_confirmation");
    let candidates = saved["match_candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0]["tmdb_id"], 603);

    let listed = app
        .clone()
        .oneshot(get("/api/v1/items/needs-confirmation"))
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    let listed = body_json(listed).await;
    let items = listed["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], "m1");
    assert_eq!(items[0]["candidates"][0]["tmdb_id"], 603);

    let identified = app
        .clone()
        .oneshot(json_request(
            Method::POST,
            "/api/v1/items/m1/identify",
            serde_json::json!({ "tmdb_id": 603 }),
        ))
        .await
        .unwrap();
    assert_eq!(identified.status(), StatusCode::OK);

    let poster = app
        .clone()
        .oneshot(get("/api/v1/items/m1/poster"))
        .await
        .unwrap();
    assert_eq!(poster.status(), StatusCode::OK);
    let bytes = to_bytes(poster.into_body(), usize::MAX).await.unwrap();
    assert_eq!(&bytes[..], b"JPEG");

    let still_listed = app
        .oneshot(get("/api/v1/items/needs-confirmation"))
        .await
        .unwrap();
    let still_listed = body_json(still_listed).await;
    assert_eq!(still_listed["items"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn details_carry_the_library_facts_next_to_the_tmdb_review() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search/movie"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"results":[{"id":42,"title":"My Movie","release_date":"2022-05-01"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/movie/42"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"id":42,"title":"My Movie","overview":"A review.",
                "runtime":101,"vote_average":7.5,"genres":[{"name":"Drama"}],
                "status":"Released","tagline":"A tagline","release_date":"2022-05-01"}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/movie/42/credits"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"cast":[{"name":"An Actor","character":"Lead","order":0}],
                "crew":[{"name":"A Director","job":"Director"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime, monitor_mode, quality_profile)
         VALUES ('m1', 'movie', 'My Movie', 2022, '/movies/My Movie (2022)/My Movie.mkv',
                 1, 1700000000, 'none', 'HD-1080p')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let provider = TmdbProvider::with_base_url("test-key", server.uri())
        .unwrap()
        .with_cache(MetadataCache::new(pool.clone()));
    *state.tmdb.write().unwrap() = Some(Arc::new(provider));
    let app = router_with_state(state);

    let response = app.oneshot(get("/api/v1/items/m1/details")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["tmdb_id"], 42);
    assert_eq!(body["quality_profile"], "HD-1080p");
    assert_eq!(body["monitored"], false);
    assert_eq!(body["added_at"], "2023-11-14 22:13:20");
    assert_eq!(body["runtime_minutes"], 101);
    assert_eq!(body["cast"][0]["name"], "An Actor");
    assert_eq!(body["crew"][0]["role"], "Director");
}

#[tokio::test]
async fn details_and_episodes_follow_the_ui_language() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search/movie"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"results":[{"id":42,"title":"My Movie","release_date":"2022-05-01"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    // Only the French detail answers, so a request without `language=fr` fails.
    Mock::given(method("GET"))
        .and(path("/movie/42"))
        .and(query_param("language", "fr"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"id":42,"title":"Mon Film","overview":"Une critique en francais.",
                "tagline":"Une accroche","genres":[{"name":"Drame"}],"status":"Sorti",
                "runtime":101,"vote_average":7.5,"release_date":"2022-05-01"}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/movie/42/credits"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(r#"{"cast":[],"crew":[]}"#, "application/json"),
        )
        .mount(&server)
        .await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime)
         VALUES ('m1', 'movie', 'My Movie', 2022, '/movies/My Movie (2022)/My Movie.mkv',
                 1, 1700000000)",
    )
    .execute(&pool)
    .await
    .unwrap();
    // What the Settings > General language chips store.
    sqlx::query("INSERT INTO settings (key, value) VALUES ('ui_language', 'fr')")
        .execute(&pool)
        .await
        .unwrap();

    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let provider = TmdbProvider::with_base_url("test-key", server.uri())
        .unwrap()
        .with_cache(MetadataCache::new(pool.clone()));
    *state.tmdb.write().unwrap() = Some(Arc::new(provider));
    let app = router_with_state(state);

    let response = app.oneshot(get("/api/v1/items/m1/details")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["overview"], "Une critique en francais.");
    assert_eq!(body["tagline"], "Une accroche");
    assert_eq!(body["genres"][0], "Drame");
}

/// Anime can be matched on TVDB, which carries no synopsis, cast or translation
/// in our storage. TMDB still supplies the text, so the page is not empty.
#[tokio::test]
async fn anime_matched_on_tvdb_still_gets_the_tmdb_review() {
    let (_directory, pool) = test_pool().await;
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v4/login"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(r#"{"data":{"token":"tok"}}"#, "application/json"),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/v4/search"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"data":[{"tvdb_id":"121361","name":"My Anime","year":"2013"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/search/tv"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"results":[{"id":777,"name":"My Anime","first_air_date":"2013-04-01"}]}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    // Only the French detail answers, so the language has to reach TMDB.
    Mock::given(method("GET"))
        .and(path("/tv/777"))
        .and(query_param("language", "fr"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"id":777,"name":"Mon Anime","overview":"Un synopsis en francais.",
                "first_air_date":"2013-04-01","genres":[{"name":"Animation"}],
                "status":"Ended","number_of_seasons":1,"number_of_episodes":2}"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/tv/777/credits"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(r#"{"cast":[],"crew":[]}"#, "application/json"),
        )
        .mount(&server)
        .await;
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime)
         VALUES ('a1', 'anime', 'My Anime', 0, '/anime/My Anime/My Anime S01E01.mkv',
                 1, 1700000000)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO settings (key, value) VALUES ('anime_metadata_source', 'tvdb')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO settings (key, value) VALUES ('ui_language', 'fr')")
        .execute(&pool)
        .await
        .unwrap();
    unsafe {
        std::env::set_var("ONERARRT_TVDB_BASE_URL", server.uri());
    }

    let state = AppState::from_pool(pool.clone()).await.unwrap();
    let provider = TmdbProvider::with_base_url("test-key", server.uri())
        .unwrap()
        .with_cache(MetadataCache::new(pool.clone()));
    *state.tmdb.write().unwrap() = Some(Arc::new(provider));
    state.set_tvdb(Some(Arc::new(onerarrt::media::tvdb::TvdbProvider::new(
        "test-key",
    ))));
    let app = router_with_state(state);

    let response = app.oneshot(get("/api/v1/items/a1/details")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["tmdb_id"], 777);
    assert_eq!(body["overview"], "Un synopsis en francais.");
    assert_eq!(body["genres"][0], "Animation");
    unsafe {
        std::env::remove_var("ONERARRT_TVDB_BASE_URL");
    }
}
