#![cfg(feature = "arr")]
//! qBittorrent RSS feeds and auto-download rules, through onerarrt's API.
//!
//! A wiremock server stands in for qBittorrent; the onerarrt router resolves
//! the named download client and proxies the `rss/*` calls.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use onerarrt::api::{AppState, DownloadClientCfg, router_with_state};
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db::{self, SqlitePool};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tower::ServiceExt;
use wiremock::matchers::{body_string_contains, header as header_matcher, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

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

async fn app_with_client(server: &MockServer, kind: &str) -> (TempDir, Router) {
    let directory = TempDir::new().unwrap();
    let config = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: directory.path().join("rss.db"),
        },
        downloads: Downloads::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&config).await.unwrap();
    let pool: SqlitePool = db::connect(&config).await.unwrap();
    let mut state = AppState::from_pool(pool).await.unwrap();
    state.download_client_cfgs = Arc::new(Mutex::new(vec![DownloadClientCfg {
        kind: kind.to_string(),
        name: "main".to_string(),
        url: server.uri(),
        username: Some("admin".to_string()),
        password: Some("secret".to_string()),
        save_path: None,
        category: None,
        tags: None,
        ..Default::default()
    }]));
    (directory, router_with_state(state))
}

fn get(uri: &str) -> Request<Body> {
    Request::builder().uri(uri).body(Body::empty()).unwrap()
}

fn send(method: Method, uri: &str, body: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

async fn body_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn list_feeds_flattens_nested_tree_and_error_flags() {
    let server = MockServer::start().await;
    login_mock().mount(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/v2/rss/items"))
        .and(header_matcher("Cookie", "SID=abc123"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "application/json")
                .set_body_string(
                    r#"{
                        "Top": {
                            "url": "https://example.test/top.xml",
                            "title": "Top Feed",
                            "lastBuildDate": "Mon, 01 Dec 2026 00:00:00 GMT",
                            "isLoading": false,
                            "hasError": false
                        },
                        "Shows": {
                            "Anime": {
                                "url": "https://example.test/anime.xml",
                                "title": "Anime",
                                "isLoading": true,
                                "hasError": true
                            }
                        }
                    }"#,
                ),
        )
        .expect(1)
        .mount(&server)
        .await;

    let (_dir, app) = app_with_client(&server, "qbittorrent").await;
    let res = app
        .oneshot(get("/api/v1/download-clients/main/rss/feeds"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let feeds = body_json(res).await;
    let feeds = feeds.as_array().unwrap();
    assert_eq!(feeds.len(), 2);

    let top = feeds.iter().find(|f| f["path"] == "Top").unwrap();
    assert_eq!(top["url"], "https://example.test/top.xml");
    assert_eq!(top["title"], "Top Feed");
    assert_eq!(top["has_error"], false);

    let anime = feeds.iter().find(|f| f["path"] == "Shows\\Anime").unwrap();
    assert_eq!(anime["is_loading"], true);
    assert_eq!(anime["has_error"], true);
}

#[tokio::test]
async fn add_and_remove_feed() {
    let server = MockServer::start().await;
    login_mock().mount(&server).await;
    Mock::given(method("POST"))
        .and(path("/api/v2/rss/addFeed"))
        .and(body_string_contains(
            "url=https%3A%2F%2Fexample.test%2Ffeed.xml",
        ))
        .and(body_string_contains("path=Shows"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v2/rss/removeItem"))
        .and(body_string_contains("path=Shows%5Cfeed"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let (_dir, app) = app_with_client(&server, "qbittorrent").await;

    let add = send(
        Method::POST,
        "/api/v1/download-clients/main/rss/feeds",
        r#"{"url":"https://example.test/feed.xml","path":"Shows"}"#,
    );
    let res = app.clone().oneshot(add).await.unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);

    let remove = send(
        Method::DELETE,
        "/api/v1/download-clients/main/rss/feeds",
        r#"{"path":"Shows\\feed"}"#,
    );
    let res = app.oneshot(remove).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn set_list_and_remove_rule() {
    let server = MockServer::start().await;
    login_mock().mount(&server).await;
    Mock::given(method("POST"))
        .and(path("/api/v2/rss/setRule"))
        .and(body_string_contains("ruleName=Anime"))
        .and(body_string_contains("mustContain"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/v2/rss/rules"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "application/json")
                .set_body_string(
                    r#"{"Anime":{"enabled":true,"mustContain":"1080p","mustNotContain":"","useRegex":false,"episodeFilter":"","smartFilter":false,"previouslyMatchedEpisodes":[],"affectedFeeds":["https://example.test/anime.xml"],"ignoreDays":0,"lastMatch":"","addPaused":null,"assignedCategory":"","savePath":"","torrentContentLayout":null}}"#,
                ),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v2/rss/removeRule"))
        .and(body_string_contains("ruleName=Anime"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let (_dir, app) = app_with_client(&server, "qbittorrent").await;

    let set = send(
        Method::POST,
        "/api/v1/download-clients/main/rss/rules",
        r#"{"name":"Anime","rule":{"mustContain":"1080p","affectedFeeds":["https://example.test/anime.xml"]}}"#,
    );
    assert_eq!(
        app.clone().oneshot(set).await.unwrap().status(),
        StatusCode::OK
    );

    let res = app
        .clone()
        .oneshot(get("/api/v1/download-clients/main/rss/rules"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let rules = body_json(res).await;
    let rules = rules.as_array().unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0]["name"], "Anime");
    assert_eq!(rules[0]["rule"]["mustContain"], "1080p");

    let remove = send(
        Method::DELETE,
        "/api/v1/download-clients/main/rss/rules",
        r#"{"name":"Anime"}"#,
    );
    assert_eq!(app.oneshot(remove).await.unwrap().status(), StatusCode::OK);
}

#[tokio::test]
async fn unknown_instance_is_404() {
    let server = MockServer::start().await;
    let (_dir, app) = app_with_client(&server, "qbittorrent").await;
    let res = app
        .oneshot(get("/api/v1/download-clients/missing/rss/feeds"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn non_qbittorrent_instance_is_400() {
    let server = MockServer::start().await;
    let (_dir, app) = app_with_client(&server, "transmission").await;
    let res = app
        .oneshot(get("/api/v1/download-clients/main/rss/feeds"))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}
