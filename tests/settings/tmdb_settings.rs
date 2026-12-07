#![cfg(feature = "media")]
//! Settings > General > Metadata. Its own test binary: it points TMDB at a fake server
//! through the environment.
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use onerarrt::api::{AppState, router_with_state};
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db;
use tempfile::TempDir;
use tower::ServiceExt;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn save(key: &str) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/api/v1/settings/metadata")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({ "tmdb_api_key": key }).to_string(),
        ))
        .unwrap()
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap()
}

#[tokio::test]
async fn a_key_is_checked_with_tmdb_then_used_without_a_restart() {
    let tmdb = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/configuration"))
        .and(query_param("api_key", "good-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"images": {}})))
        .mount(&tmdb)
        .await;
    Mock::given(method("GET"))
        .and(path("/configuration"))
        .respond_with(
            ResponseTemplate::new(401).set_body_json(serde_json::json!({"status_code": 7})),
        )
        .mount(&tmdb)
        .await;
    // SAFETY: set before any thread of this test binary reads the environment.
    unsafe { std::env::set_var("ONERARRT_TMDB_BASE_URL", tmdb.uri()) };

    let directory = TempDir::new().unwrap();
    let config = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: directory.path().join("tmdb.db"),
        },
        downloads: Downloads::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&config).await.unwrap();
    let pool = db::connect(&config).await.unwrap();
    let app = router_with_state(AppState::from_pool(pool.clone()).await.unwrap());

    let refused = app.clone().oneshot(save("wrong-key")).await.unwrap();
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    let saved: Option<String> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'tmdb_api_key'")
            .fetch_optional(&pool)
            .await
            .unwrap();
    assert_eq!(saved, None, "a refused key is not kept");

    let accepted = json(app.clone().oneshot(save("good-key")).await.unwrap()).await;
    assert_eq!(accepted["tmdb_configured"], true);
    assert_eq!(accepted["source"], "settings");
    assert!(
        !accepted.to_string().contains("good-key"),
        "the key never comes back"
    );
    let caps = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/capabilities")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(json(caps).await["tmdb_configured"], true);

    let cleared = json(app.clone().oneshot(save("")).await.unwrap()).await;
    assert_eq!(cleared["source"], "none");
    assert_eq!(cleared["tmdb_configured"], false);
}
