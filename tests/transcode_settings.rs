#![cfg(feature = "media")]
//! Settings > Transcoding. Its own test binary: the saved encoder is process-wide.
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use onerarrt::api::{AppState, router_with_state};
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db;
use tempfile::TempDir;
use tower::ServiceExt;

fn post(body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/api/v1/settings/transcode")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn a_saved_encoder_is_used_and_kept_in_the_database() {
    let directory = TempDir::new().unwrap();
    let config = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: directory.path().join("transcode.db"),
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

    let unknown = app
        .clone()
        .oneshot(post(serde_json::json!({"encoder": "h264_magic"})))
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::BAD_REQUEST);

    let saved = app
        .clone()
        .oneshot(post(
            serde_json::json!({"encoder": "libx264", "vaapi_device": " /dev/dri/renderD129 "}),
        ))
        .await
        .unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    let body: serde_json::Value =
        serde_json::from_slice(&to_bytes(saved.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(body["encoder"], "libx264");
    assert_eq!(body["vaapi_device"], "/dev/dri/renderD129");
    assert_eq!(body["active"], "libx264");
    assert_eq!(body["hardware"], false);

    let stored: String = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'transcode'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(stored.contains("libx264"), "{stored}");
}
