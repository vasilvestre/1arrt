use axum::body::Body;
use axum::http::{Request, StatusCode};
use onerarrt::config::{Config, Database, Roots};
use onerarrt::db;
use onerarrt::jellyfin;
use onerarrt::media;
use serde_json::{Value, json};
use std::fs;
use tempfile::TempDir;
use tower::ServiceExt;

async fn body_json(res: axum::http::Response<Body>) -> Value {
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

#[tokio::test]
async fn system_info_and_public() {
    let app = jellyfin::router();
    let res = app
        .oneshot(
            Request::builder()
                .uri("/System/Info")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v = body_json(res).await;
    assert!(v["Id"].is_string());
    assert_eq!(v["ServerName"], "onerarrt");

    let app = jellyfin::router();
    let res = app
        .oneshot(
            Request::builder()
                .uri("/System/Info/Public")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v = body_json(res).await;
    assert_eq!(v["StartupWizardCompleted"], true);
}

#[tokio::test]
async fn auth_by_name() {
    let app = jellyfin::router();
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/Users/AuthenticateByName")
                .header("Content-Type", "application/json")
                .header("X-Emby-Authorization", "MediaBrowser Token=abc")
                .body(Body::from(
                    json!({"Username":"alice","Pw":"secret"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v = body_json(res).await;
    assert_eq!(v["User"]["Name"], "alice");
    assert!(v["AccessToken"].is_string());
    assert!(v["ServerId"].is_string());
}

#[tokio::test]
async fn users_me() {
    let app = jellyfin::router();
    let res = app
        .oneshot(
            Request::builder()
                .uri("/Users/Me")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v = body_json(res).await;
    assert!(v["Id"].is_string());
}

#[tokio::test]
async fn items_flow() {
    let dir = TempDir::new().unwrap();
    let root = dir.path().join("movies");
    fs::create_dir_all(root.join("Foo (2020)")).unwrap();
    fs::write(root.join("Foo (2020)/Foo (2020).mkv"), b"data").unwrap();
    let db_path = dir.path().join("t.db");
    let cfg = Config {
        bind: "127.0.0.1:8096".into(),
        roots: Roots {
            movies: Some(root.clone()),
            ..Default::default()
        },
        database: Database { path: db_path },
        downloads: Default::default(),
        tmdb_api_key: None,
        completed_downloads: None,
    };
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    media::scan::run(&pool, &cfg, false).await.unwrap();

    let app = jellyfin::router_with_pool(pool.clone());

    // list
    let res = app
        .oneshot(
            Request::builder()
                .uri("/Items")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v = body_json(res).await;
    assert_eq!(v["TotalRecordCount"], 1);
    let id = v["Items"][0]["Id"].as_str().unwrap().to_string();

    // get item
    let app = jellyfin::router_with_pool(pool.clone());
    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/Items/{}", id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // query params
    let app = jellyfin::router_with_pool(pool.clone());
    let res = app
        .oneshot(
            Request::builder()
                .uri("/Items?IncludeItemTypes=Movie&SearchTerm=Foo&StartIndex=0&Limit=10&SortBy=SortName&SortOrder=Ascending")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v = body_json(res).await;
    assert_eq!(v["TotalRecordCount"], 1);

    // playback info
    let app = jellyfin::router_with_pool(pool.clone());
    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/Items/{}/PlaybackInfo", id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v = body_json(res).await;
    assert!(v["PlaySessionId"].is_string());
    assert!(
        v["MediaSources"][0]["DirectStreamUrl"]
            .as_str()
            .unwrap()
            .contains("/stream")
    );

    // images
    let app = jellyfin::router_with_pool(pool.clone());
    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/Items/{}/Images/Primary", id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // video stream
    let app = jellyfin::router_with_pool(pool.clone());
    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/Videos/{}/stream?static=true", id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // master m3u8
    let app = jellyfin::router_with_pool(pool.clone());
    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/Videos/{}/master.m3u8", id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // audio stream may 404 for video item but endpoint exists
    let app = jellyfin::router_with_pool(pool.clone());
    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/Audio/{}/stream", id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(res.status() == StatusCode::OK || res.status() == StatusCode::NOT_FOUND);

    // user data
    let app = jellyfin::router_with_pool(pool.clone());
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/Items/{}/UserData", id))
                .header("Content-Type", "application/json")
                .body(Body::from(json!({"Played":true}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // sessions
    let app = jellyfin::router_with_pool(pool.clone());
    let res = app
        .oneshot(
            Request::builder()
                .uri("/Sessions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // play state
    for path in [
        "/Sessions/Playing",
        "/Sessions/Playing/Progress",
        "/Sessions/Playing/Stopped",
    ] {
        let app = jellyfin::router_with_pool(pool.clone());
        let res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(path)
                    .header("Content-Type", "application/json")
                    .body(Body::from(json!({"ItemId": id}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
    }

    // shows endpoints
    let app = jellyfin::router_with_pool(pool);
    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/Shows/{}/Seasons", id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn shows_next_up() {
    let app = jellyfin::router();
    let res = app
        .oneshot(
            Request::builder()
                .uri("/Shows/NextUp")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn websocket_upgrade() {
    let app = jellyfin::router();
    let res = app
        .oneshot(
            Request::builder()
                .uri("/socket")
                .header("Connection", "Upgrade")
                .header("Upgrade", "websocket")
                .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
                .header("Sec-WebSocket-Version", "13")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SWITCHING_PROTOCOLS);
    assert!(res.headers().get("Sec-WebSocket-Accept").is_some());
}
