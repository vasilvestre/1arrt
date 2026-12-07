//! Read-only qBittorrent instance dashboard: health, live torrent list and
//! per-tracker stats, plus the admin gate and the non-qBittorrent/unknown
//! name errors.
#![cfg(feature = "arr")]

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use onerarrt::api::{AppState, DownloadClientCfg};
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db;
use onerarrt::web::{self, Metrics};
use tempfile::TempDir;
use tower::ServiceExt;
use wiremock::matchers::{body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn test_config(dir: &TempDir) -> Config {
    Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: dir.path().join("onerarrt.db"),
        },
        downloads: Downloads::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    }
}

async fn migrated_pool(cfg: &Config) -> db::SqlitePool {
    db::migrate(cfg).await.expect("migrations run");
    db::connect(cfg).await.expect("database connects")
}

fn qbit_cfg(name: &str, url: String) -> DownloadClientCfg {
    DownloadClientCfg {
        kind: "qbittorrent".into(),
        name: name.into(),
        url,
        username: Some("admin".into()),
        password: Some("secret".into()),
        save_path: None,
        category: None,
        tags: None,
        ..Default::default()
    }
}

fn login_mock() -> Mock {
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .and(body_string_contains("username=admin"))
        .and(body_string_contains("password=secret"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Set-Cookie", "SID=abc123; HttpOnly; path=/")
                .set_body_string("Ok."),
        )
}

async fn app_with(cfgs: Vec<DownloadClientCfg>) -> axum::Router {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    let pool = migrated_pool(&cfg).await;
    let state = AppState::default();
    *state.download_client_cfgs.lock().unwrap() = cfgs;
    web::router(state, pool, Metrics::new().unwrap())
}

async fn get_json(app: axum::Router, uri: &str) -> (StatusCode, serde_json::Value) {
    let response = app
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let value = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, value)
}

#[tokio::test]
async fn health_reports_reachable_instance() {
    let server = MockServer::start().await;
    login_mock().mount(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/v2/app/version"))
        .and(header("Cookie", "SID=abc123"))
        .respond_with(ResponseTemplate::new(200).set_body_string("v4.6.0"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v2/app/webapiVersion"))
        .and(header("Cookie", "SID=abc123"))
        .respond_with(ResponseTemplate::new(200).set_body_string("2.9.3"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v2/transfer/info"))
        .and(header("Cookie", "SID=abc123"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"{"dl_info_speed":1024,"up_info_speed":2048}"#,
            "application/json",
        ))
        .mount(&server)
        .await;

    let app = app_with(vec![qbit_cfg("main", server.uri())]).await;
    let (status, body) = get_json(app, "/api/v1/download-clients/main/health").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["name"], "main");
    assert_eq!(body["reachable"], true);
    assert_eq!(body["app_version"], "v4.6.0");
    assert_eq!(body["webapi_version"], "2.9.3");
    assert_eq!(body["dl_speed"], 1024);
    assert_eq!(body["up_speed"], 2048);
    assert!(body["error"].is_null());
}

#[tokio::test]
async fn health_reports_unreachable_instance() {
    // No mock server: the configured URL points at a closed port.
    let app = app_with(vec![qbit_cfg("dead", "http://127.0.0.1:1".into())]).await;
    let (status, body) = get_json(app, "/api/v1/download-clients/dead/health").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["reachable"], false);
    assert!(body["error"].is_string());
}

#[tokio::test]
async fn torrents_lists_and_maps_fields() {
    let server = MockServer::start().await;
    login_mock().mount(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .and(header("Cookie", "SID=abc123"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"[
                {"hash":"a1","name":"One","state":"downloading","progress":0.5,"ratio":0.25,"size":1000,"dlspeed":10,"upspeed":2},
                {"hash":"a2","name":"Two","state":"uploading","progress":1.0,"ratio":2.0,"size":2000,"dlspeed":0,"upspeed":5}
            ]"#,
            "application/json",
        ))
        .mount(&server)
        .await;

    let app = app_with(vec![qbit_cfg("main", server.uri())]).await;
    let (status, body) = get_json(app, "/api/v1/download-clients/main/torrents").await;

    assert_eq!(status, StatusCode::OK);
    let rows = body["torrents"].as_array().expect("torrents array");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["hash"], "a1");
    assert_eq!(rows[0]["name"], "One");
    assert_eq!(rows[0]["state"], "downloading");
    assert_eq!(rows[0]["ratio"], 0.25);
    assert_eq!(rows[0]["size"], 1000);
    assert_eq!(rows[1]["upspeed"], 5);
}

#[tokio::test]
async fn tracker_stats_aggregate_and_skip_pseudo_trackers() {
    let server = MockServer::start().await;
    login_mock().mount(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"[
                {"hash":"a1","name":"One","state":"uploading","progress":1.0,"ratio":1.0,"size":1000},
                {"hash":"a2","name":"Two","state":"uploading","progress":1.0,"ratio":3.0,"size":2000}
            ]"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/trackers"))
        .and(wiremock::matchers::query_param("hash", "a1"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"[
                {"url":"** [DHT] **"},
                {"url":"** [PeX] **"},
                {"url":"http://tracker.example.com:6969/announce"}
            ]"#,
            "application/json",
        ))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/trackers"))
        .and(wiremock::matchers::query_param("hash", "a2"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            r#"[
                {"url":"udp://tracker.example.com:80/announce"},
                {"url":"https://other.example.org/announce"}
            ]"#,
            "application/json",
        ))
        .mount(&server)
        .await;

    let app = app_with(vec![qbit_cfg("main", server.uri())]).await;
    let (status, body) = get_json(app, "/api/v1/download-clients/main/tracker-stats").await;

    assert_eq!(status, StatusCode::OK);
    let rows = body["trackers"].as_array().expect("trackers array");
    // tracker.example.com (both torrents) and other.example.org (one torrent).
    assert_eq!(rows.len(), 2);
    let example = rows
        .iter()
        .find(|r| r["host"] == "tracker.example.com")
        .expect("tracker.example.com present");
    assert_eq!(example["torrents"], 2);
    assert_eq!(example["size"], 3000);
    assert_eq!(example["average_ratio"], 2.0);
    let other = rows
        .iter()
        .find(|r| r["host"] == "other.example.org")
        .expect("other.example.org present");
    assert_eq!(other["torrents"], 1);
    assert_eq!(other["size"], 2000);
    assert_eq!(other["average_ratio"], 3.0);
}

#[tokio::test]
async fn non_qbittorrent_client_is_rejected_with_400() {
    let mut cfg = qbit_cfg("trans", "http://127.0.0.1:1".into());
    cfg.kind = "transmission".into();
    let app = app_with(vec![cfg]).await;
    let (status, _) = get_json(app, "/api/v1/download-clients/trans/health").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn unknown_client_is_404() {
    let app = app_with(Vec::new()).await;
    let (status, _) = get_json(app, "/api/v1/download-clients/missing/health").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
