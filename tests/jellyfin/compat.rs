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
    let version = v["Version"].as_str().expect("version string");
    let major: u32 = version
        .split('.')
        .next()
        .and_then(|part| part.parse().ok())
        .expect("major version");
    assert!(
        major >= 10,
        "Jellyfin clients reject old versions: {version}"
    );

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
    assert!(v["Version"].as_str().is_some_and(|value| !value.is_empty()));
}

#[tokio::test]
async fn cors_allows_other_origins() {
    let app = jellyfin::router();
    let res = app
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/System/Info/Public")
                .header("Origin", "http://localhost:1234")
                .header("Access-Control-Request-Method", "GET")
                .header("Access-Control-Request-Headers", "x-emby-authorization")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let headers = res.headers();
    assert_eq!(
        headers["access-control-allow-origin"],
        "http://localhost:1234"
    );
    assert_eq!(headers["access-control-allow-credentials"], "true");
    assert!(
        headers["access-control-allow-headers"]
            .to_str()
            .unwrap()
            .contains("x-emby-authorization")
    );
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
    assert_eq!(v["User"]["ServerId"], v["ServerId"]);
}

#[tokio::test]
async fn display_preferences_returns_custom_prefs() {
    let app = jellyfin::router();
    let res = app
        .oneshot(
            Request::builder()
                .uri("/DisplayPreferences/usersettings?userId=u1&client=emby")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body["Id"], "usersettings");
    assert_eq!(body["Client"], "emby");
    assert!(body["CustomPrefs"].is_object());
}

#[tokio::test]
async fn users_public_is_a_list() {
    let app = jellyfin::router();
    let res = app
        .oneshot(
            Request::builder()
                .uri("/Users/Public")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let users = body_json(res).await;
    let users = users
        .as_array()
        .expect("Jellyfin /Users/Public returns a list");
    assert_eq!(users[0]["Name"], "admin");
    assert_eq!(users[0]["HasPassword"], false);
}

#[tokio::test]
async fn routes_are_case_insensitive_for_jellyfin_media_player() {
    let app = jellyfin::router();
    for uri in [
        "/users/public",
        "/system/info/public",
        "/system/ping",
        "/QuickConnect/Enabled",
        "/quickconnect/enabled",
    ] {
        let res = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "GET {uri}");
        if uri.eq_ignore_ascii_case("/quickconnect/enabled") {
            assert_eq!(body_json(res).await, json!(false));
        }
    }

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/Users/authenticatebyname")
                .header("Content-Type", "application/json")
                .body(Body::from(
                    json!({"Username": "alice", "Pw": "secret"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // A stale token on a public endpoint must not hide the login screen.
    let res = app
        .oneshot(
            Request::builder()
                .uri("/branding/configuration")
                .header("X-Emby-Token", "stale")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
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
        access: None,
        url_base: String::new(),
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
        v["MediaSources"][0]["TranscodingUrl"]
            .as_str()
            .unwrap()
            .contains("master.m3u8")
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
async fn item_detail_images_and_user_item_aliases() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    let metadata = json!({
        "poster_url": "https://image.tmdb.org/t/p/w780/poster.jpg",
        "backdrop_url": "https://image.tmdb.org/t/p/w780/backdrop.jpg",
        "overview": "A film",
    })
    .to_string();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime, metadata_json) \
         VALUES ('m1', 'Movie', 'Film', 2024, '/tmp/m1.mp4', 10, '2026-01-01T00:00:00Z', ?)",
    )
    .bind(metadata)
    .execute(&pool)
    .await
    .unwrap();
    let app = jellyfin::router_with_pool(pool);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Users/u1/Items/m1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let item = body_json(res).await;
    assert_eq!(item["Id"], "m1");
    assert_eq!(item["ImageTags"]["Primary"], "primary");
    assert_eq!(item["BackdropImageTags"][0], "backdrop");
    assert_eq!(item["Overview"], "A film");
    assert_eq!(item["UserData"]["Key"], "m1");
    assert_eq!(item["ServerId"], item["ServerId"].as_str().unwrap());
    assert_eq!(item["Genres"].as_array().unwrap().len(), 0);
    assert_eq!(item["LocationType"], "FileSystem");
    assert_eq!(item["IsMovie"], true);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/users/u1/items/m1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    for uri in ["/UserItems/Resume", "/UserItems/m1/UserData"] {
        let res = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "GET {uri}");
    }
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
// DLNA discovery endpoint tests.

use onerarrt::api::AppState;
use onerarrt::config::Downloads;
use onerarrt::web::Metrics;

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

#[tokio::test]
async fn description_is_served() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    let metrics = Metrics::new().unwrap();
    let app = onerarrt::web::router(AppState::default(), pool, metrics);

    let res = app
        .oneshot(
            Request::builder()
                .uri("/dlna/description.xml")
                .header("host", "127.0.0.1:8096")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let xml = String::from_utf8_lossy(&body);
    assert!(xml.contains("urn:schemas-upnp-org:device:MediaServer:1"));
    assert!(xml.contains("http://127.0.0.1:8096/"));
}

#[tokio::test]
async fn dlna_browse_lists_items() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('d1','Movie','DLNA Movie',2024,'/tmp/d1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let metrics = Metrics::new().unwrap();
    let app = onerarrt::web::router(AppState::default(), pool, metrics);

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/dlna/control")
                .header("host", "127.0.0.1:8096")
                .header("soapaction", "\"urn:schemas-upnp-org:service:ContentDirectory:1#Browse\"")
                .body(Body::from(
                    r#"<s:Envelope><s:Body><u:Browse><ObjectID>movies</ObjectID></u:Browse></s:Body></s:Envelope>"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let xml = String::from_utf8_lossy(&body);
    assert!(xml.contains("BrowseResponse"));
    assert!(xml.contains("DLNA Movie"));
}

#[tokio::test]
async fn metadata_surface_endpoints() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query("INSERT INTO studios (name) VALUES ('Warner')")
        .execute(&pool)
        .await
        .unwrap();
    let app = jellyfin::router_with_pool(pool);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Studios")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_json(res).await;
    assert_eq!(body["Items"][0]["Name"], "Warner");

    for uri in ["/Genres", "/Persons"] {
        let res = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert!(body_json(res).await["Items"].is_array());
    }
}

#[tokio::test]
async fn similar_items_and_playlists() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    for (id, title) in [("m1", "First"), ("m2", "Second")] {
        sqlx::query(
            "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES (?, 'Movie', ?, 2024, ?, 10, '2026-01-01T00:00:00Z')",
        )
        .bind(id)
        .bind(title)
        .bind(format!("/tmp/{id}.mp4"))
        .execute(&pool)
        .await
        .unwrap();
    }
    let app = jellyfin::router_with_pool(pool.clone());

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Items/m1/Similar")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body["TotalRecordCount"], 1);
    assert_eq!(body["Items"][0]["Id"], "m2");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/Playlists?name=Favorites")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let id = body_json(res).await["Id"].as_str().unwrap().to_string();
    sqlx::query("INSERT INTO playlist_items (playlist_id, item_id) VALUES (?, 'm1')")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Playlists")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Items"][0]["Name"], "Favorites");

    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/Playlists/{id}/Items"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Items"][0]["Id"], "m1");
}

#[tokio::test]
async fn chapters_and_trickplay_endpoints() {
    let app = jellyfin::router();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Items/any/Chapters")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(body_json(res).await, json!([]));

    for uri in ["/Videos/any/Trickplay/320/0", "/Items/any/Trickplay/320/0"] {
        let res = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers().get("content-type").unwrap(), "image/png");
    }
}

#[tokio::test]
async fn library_and_person_endpoints() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('lib1','Movie','Lib Movie',2024,'/tmp/lib1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let app = jellyfin::router_with_pool(pool);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Library/MediaFolders")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Items"][0]["Name"], "Movie");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Persons/Alice")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Name"], "Alice");

    let res = app
        .oneshot(
            Request::builder()
                .uri("/Users/u1/Items")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Items"][0]["Id"], "lib1");
}

#[tokio::test]
async fn client_bootstrap_endpoints() {
    let app = jellyfin::router();
    for (uri, field) in [
        ("/System/Configuration", "ServerName"),
        ("/Branding/Configuration", "LoginDisclaimer"),
        ("/Users/u1/Policy", "IsAdministrator"),
    ] {
        let res = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert!(
            body_json(res).await.get(field).is_some(),
            "missing {field} for {uri}"
        );
    }
}

#[tokio::test]
async fn entity_detail_and_playlist_delete() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query("INSERT INTO playlists (id, name) VALUES ('p1','Favorites')")
        .execute(&pool)
        .await
        .unwrap();
    let app = jellyfin::router_with_pool(pool.clone());

    for (uri, kind) in [("/Studios/Warner", "Studio"), ("/Genres/Drama", "Genre")] {
        let res = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(body_json(res).await["Type"], kind);
    }

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Users/u1/FavoriteItems")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["TotalRecordCount"], 0);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Playlists/p1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Name"], "Favorites");

    let res = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/Playlists/p1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM playlists")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn seasons_and_episodes_are_grouped() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    for (id, season, episode) in [("e1", 1, 1), ("e2", 1, 2), ("e3", 2, 1)] {
        sqlx::query(
            "INSERT INTO episodes (id, series_id, season, episode, title, path) VALUES (?, 's1', ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(season)
        .bind(episode)
        .bind(format!("Episode {season}x{episode}"))
        .bind(format!("/tmp/{id}.mkv"))
        .execute(&pool)
        .await
        .unwrap();
    }
    let app = jellyfin::router_with_pool(pool);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Shows/s1/Seasons")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["TotalRecordCount"], 2);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Shows/s1/Episodes")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["TotalRecordCount"], 3);

    let res = app
        .oneshot(
            Request::builder()
                .uri("/Shows/s1/Episodes?season=2")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body["TotalRecordCount"], 1);
    assert_eq!(body["Items"][0]["IndexNumber"], 1);
}

#[tokio::test]
async fn collections_are_exposed_as_boxsets() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query("INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('cm1','Movie','Collection Movie',2024,'/tmp/cm1.mp4',10,'2026-01-01T00:00:00Z')")
        .execute(&pool)
        .await
        .unwrap();
    let collection_id: i64 =
        sqlx::query_scalar("INSERT INTO collections (name) VALUES ('Favorites') RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::query("INSERT INTO collection_items (collection_id, item_id) VALUES (?, 'cm1')")
        .bind(collection_id)
        .execute(&pool)
        .await
        .unwrap();
    let app = jellyfin::router_with_pool(pool);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Collections")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body["Items"][0]["Type"], "BoxSet");
    assert_eq!(body["Items"][0]["Name"], "Favorites");

    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/Collections/collection-{collection_id}/Items"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Items"][0]["Id"], "cm1");
}

#[tokio::test]
async fn trickplay_generates_jpeg_from_video() {
    let ok = std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    if !ok {
        return;
    }
    let dir = TempDir::new().unwrap();
    let video = dir.path().join("clip.mp4");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=320x240:d=3",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&video)
        .status()
        .unwrap();
    assert!(status.success());

    let cfg = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: dir.path().join("trickplay.db"),
        },
        downloads: Default::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('tp','Movie','Clip',2024,?,10,'2026-01-01T00:00:00Z')",
    )
    .bind(video.to_string_lossy().to_string())
    .execute(&pool)
    .await
    .unwrap();
    let app = jellyfin::router_with_pool(pool);

    let res = app
        .oneshot(
            Request::builder()
                .uri("/Items/tp/Trickplay/160/0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers().get("content-type").unwrap(), "image/jpeg");
}

#[tokio::test]
async fn user_resume_and_latest_items() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('r1','Movie','Resume Movie',2024,'/tmp/r1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO playback_state (item_id, position_seconds, watched) VALUES ('r1', 42.0, 0)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let app = jellyfin::router_with_pool(pool);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Users/u1/ResumeItems")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Items"][0]["Id"], "r1");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Users/u1/Latest")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Items"][0]["Id"], "r1");

    let res = app
        .oneshot(
            Request::builder()
                .uri("/Users/u1/PlayingItems")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["TotalRecordCount"], 0);
}

#[tokio::test]
async fn dlna_scpd_and_eventing() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    let metrics = Metrics::new().unwrap();
    let app = onerarrt::web::router(AppState::default(), pool, metrics);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/dlna/scpd.xml")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&body).contains("<name>Browse</name>"));

    let res = app
        .oneshot(
            Request::builder()
                .method("SUBSCRIBE")
                .uri("/dlna/event")
                .header("CALLBACK", "<http://127.0.0.1/cb>")
                .header("NT", "upnp:event")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers().get("sid").is_some());
}

#[tokio::test]
async fn latest_counts_and_theme_endpoints() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('lc1','Movie','Latest Movie',2024,'/tmp/lc1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let app = jellyfin::router_with_pool(pool);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Items/Latest")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await[0]["Id"], "lc1");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Items/Counts")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["MovieCount"], 1);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Items/lc1/ThemeMedia")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(body_json(res).await["ThemeVideosResult"].is_object());

    let res = app
        .oneshot(
            Request::builder()
                .uri("/Shows/Upcoming")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["TotalRecordCount"], 0);
}

#[tokio::test]
async fn ping_scoped_items_and_session_capabilities() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('pi1','Movie','Ping Movie',2024,'/tmp/pi1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO playback_state (item_id, position_seconds, watched) VALUES ('pi1', 10.0, 0)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let app = jellyfin::router_with_pool(pool);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/System/Ping")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Users/u1/Items/Latest")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await[0]["Id"], "pi1");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Users/u1/Items/Resume")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Items"][0]["Id"], "pi1");

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/Sessions/Capabilities/Full")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn dlna_capability_actions() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    let metrics = Metrics::new().unwrap();
    let app = onerarrt::web::router(AppState::default(), pool, metrics);

    for (action, needle) in [
        ("GetSortCapabilities", "dc:title"),
        ("GetSystemUpdateID", "<Id>1</Id>"),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/dlna/control")
                    .body(Body::from(format!(
                        r#"<s:Envelope><s:Body><u:{action}/></s:Body></s:Envelope>"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&body).contains(needle));
    }
}

#[tokio::test]
async fn item_images_media_sources_and_person_items() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('im1','Movie','Image Movie',2024,'/tmp/im1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let app = jellyfin::router_with_pool(pool);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Items/im1/Images")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(body_json(res).await.is_array());

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Items/im1/MediaSources")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let sources = body_json(res).await;
    assert_eq!(sources[0]["Path"], "/tmp/im1.mp4");
    assert_eq!(sources[0]["Container"], "mp4");

    let res = app
        .oneshot(
            Request::builder()
                .uri("/Persons/Alice/Items")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["TotalRecordCount"], 0);
}

#[tokio::test]
async fn jellyfin_genre_and_person_items() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('g1','Movie','Genre Movie',2024,'/tmp/g1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO genres (id, name) VALUES (1,'Action')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO item_genres (item_id, genre_id) VALUES ('g1',1)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO persons (id, name) VALUES (1,'Keanu')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO item_persons (item_id, person_id, role) VALUES ('g1',1,'actor')")
        .execute(&pool)
        .await
        .unwrap();
    let app = jellyfin::router_with_pool(pool);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Genres")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Items"][0]["Name"], "Action");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Genres/genre-1/Items")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Items"][0]["Id"], "g1");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Persons")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Items"][0]["Name"], "Keanu");

    let res = app
        .oneshot(
            Request::builder()
                .uri("/Persons/person-1/Items")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["Items"][0]["Id"], "g1");
}

#[tokio::test]
async fn dlna_root_browse_lists_containers() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('d1','Movie','DLNA Movie',2024,'/tmp/d1.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let metrics = Metrics::new().unwrap();
    let app = onerarrt::web::router(AppState::default(), pool, metrics);
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/dlna/control")
                .header("host", "127.0.0.1:8096")
                .body(Body::from(
                    "<s:Envelope><s:Body><u:Browse><ObjectID>0</ObjectID></u:Browse></s:Body></s:Envelope>",
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let xml = String::from_utf8_lossy(&body);
    assert!(xml.contains("object.container.storageFolder"));
    assert!(xml.contains("Movie"), "xml: {xml}");
}

#[tokio::test]
async fn user_policy_persists_and_session_ping() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    let app = jellyfin::router_with_pool(pool);

    let set = Request::builder()
        .method("POST")
        .uri("/Users/u1/Policy")
        .header("content-type", "application/json")
        .body(Body::from(
            r#"{"IsAdministrator":true,"EnableAllFolders":false}"#,
        ))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(set).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Users/u1/Policy")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body["IsAdministrator"], true);
    assert_eq!(body["EnableAllFolders"], false);

    for uri in ["/Sessions/abc/Ping", "/Sessions/Logout"] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
    }
}

#[tokio::test]
async fn session_reporting_tracks_and_stops() {
    let app = jellyfin::router();
    let report = Request::builder()
        .method("POST")
        .uri("/Sessions/Playing")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"ItemId":"item1","PlaySessionId":"ps1"}"#))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(report).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Sessions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 1);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/Sessions/ps1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await["ItemId"], "item1");

    let stop = Request::builder()
        .method("POST")
        .uri("/Sessions/Playing/Stopped")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"PlaySessionId":"ps1"}"#))
        .unwrap();
    app.clone().oneshot(stop).await.unwrap();
    let res = app
        .oneshot(
            Request::builder()
                .uri("/Sessions")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(res).await.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn dlna_connection_manager_protocol_info() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    let metrics = Metrics::new().unwrap();
    let app = onerarrt::web::router(AppState::default(), pool, metrics);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/dlna/cm/scpd.xml")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&body).contains("GetProtocolInfo"));

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/dlna/cm/control")
                .header(
                    "soapaction",
                    "\"urn:schemas-upnp-org:service:ConnectionManager:1#GetProtocolInfo\"",
                )
                .body(Body::from(
                    r#"<s:Envelope><s:Body><u:GetProtocolInfo/></s:Body></s:Envelope>"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let xml = String::from_utf8_lossy(&body);
    assert!(xml.contains("SourceProtocolInfo"), "xml: {xml}");
    assert!(xml.contains("video/mp4"), "xml: {xml}");
}

#[tokio::test]
async fn dlna_browse_uses_item_container_profile() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES
         ('d2','Movie','Matroska Movie',2024,'/tmp/d2.mkv',10,'2026-01-01T00:00:00Z'),
         ('d3','Movie','MP4 Movie',2024,'/tmp/d3.mp4',10,'2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let metrics = Metrics::new().unwrap();
    let app = onerarrt::web::router(AppState::default(), pool, metrics);

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/dlna/control")
                .header("host", "127.0.0.1:8096")
                .header("user-agent", "VLC/3.0.20")
                .header(
                    "soapaction",
                    "\"urn:schemas-upnp-org:service:ContentDirectory:1#Browse\"",
                )
                .body(Body::from(
                    r#"<s:Envelope><s:Body><u:Browse><ObjectID>movies</ObjectID></u:Browse></s:Body></s:Envelope>"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let body = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let xml = String::from_utf8_lossy(&body);
    assert!(xml.contains("video/x-matroska"), "{xml}");
    assert!(xml.contains("AVC_MP4_HD"), "{xml}");
    assert!(xml.contains("/api/v1/items/d2/stream"), "{xml}");
}

#[tokio::test]
async fn playback_info_reports_real_audio_tracks_and_preferred_default() {
    let ok = std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    if !ok {
        return;
    }
    let dir = TempDir::new().unwrap();
    let video = dir.path().join("dual.mp4");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=320x240:d=1",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=880:duration=1",
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "2:a",
            "-metadata:s:a:0",
            "language=eng",
            "-metadata:s:a:1",
            "language=spa",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&video)
        .status()
        .unwrap();
    assert!(status.success());

    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    let path = video.to_string_lossy().to_string();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('dual','Movie','Dual',2024,?,10,'2026-01-01T00:00:00Z')",
    )
    .bind(&path)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_player_settings (user_id, audio_language) VALUES ('default', 'es-419')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let app = jellyfin::router_with_pool(pool.clone());
    let res = app
        .oneshot(
            Request::builder()
                .uri("/Items/dual/PlaybackInfo")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v = body_json(res).await;
    let streams = v["MediaSources"][0]["MediaStreams"].as_array().unwrap();
    assert_eq!(streams.len(), 3, "{v}");
    assert_eq!(streams[1]["Language"], "eng");
    assert_eq!(streams[2]["Language"], "spa");
    assert_eq!(v["MediaSources"][0]["DefaultAudioStreamIndex"], 2, "{v}");
    assert_eq!(streams[2]["IsDefault"], true);

    sqlx::query("DELETE FROM user_player_settings")
        .execute(&pool)
        .await
        .unwrap();
    let app = jellyfin::router_with_pool(pool.clone());
    let res = app
        .oneshot(
            Request::builder()
                .uri("/Items/dual/PlaybackInfo")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let v = body_json(res).await;
    assert_eq!(v["MediaSources"][0]["DefaultAudioStreamIndex"], 1, "{v}");
}

#[tokio::test]
async fn media_sources_list_every_copy_with_the_preferred_one_first() {
    let ok = std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    if !ok {
        return;
    }
    let dir = TempDir::new().unwrap();
    let make = |name: &str, language: &str| {
        let path = dir.path().join(name);
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=320x240:d=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-metadata:s:a:0",
                &format!("language={language}"),
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success());
        path.to_string_lossy().to_string()
    };
    let english = make("english.mp4", "eng");
    let latino = make("latino.mp4", "spa");

    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime) VALUES ('two','Movie','Two',2024,?,10,'2026-01-01T00:00:00Z')",
    )
    .bind(&english)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO media_item_copies (path, item_id, size, mtime) VALUES (?, 'two', 10, '2026-01-01T00:00:00Z')",
    )
    .bind(&latino)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_player_settings (user_id, audio_language) VALUES ('default', 'es-419')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let app = jellyfin::router_with_pool(pool.clone());
    let res = app
        .oneshot(
            Request::builder()
                .uri("/Items/two/MediaSources")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v = body_json(res).await;
    let sources = v.as_array().unwrap();
    assert_eq!(sources.len(), 2, "{v}");
    assert_eq!(
        sources[0]["Path"], latino,
        "the preferred language comes first"
    );
    assert_eq!(sources[0]["MediaStreams"][1]["Language"], "spa");
    assert_eq!(sources[1]["Path"], english);
}

#[tokio::test]
async fn item_names_follow_the_users_metadata_language() {
    let dir = TempDir::new().unwrap();
    let cfg = test_config(&dir);
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
    sqlx::query(
        "INSERT INTO media_items (id, kind, title, year, path, size, mtime, metadata_json)
         VALUES ('loc1','Movie','The Thing',1982,'/tmp/loc1.mp4',10,'2026-01-01T00:00:00Z',
                 '{\"translations\":{\"es-419\":{\"title\":\"La cosa\"}}}')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_player_settings (user_id, metadata_language) VALUES ('default','es-419')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let app = jellyfin::router_with_pool(pool);

    let res = app
        .oneshot(
            Request::builder()
                .uri("/Items?IncludeItemTypes=Movie")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let body = body_json(res).await;
    assert_eq!(body["Items"][0]["Name"], "La cosa");
}
