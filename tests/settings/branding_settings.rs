//! Settings > General > Branding: server name, slogan and login disclaimer,
//! round-tripped through the API and reflected by the Jellyfin-compat layer.
#![cfg(feature = "platform")]
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use onerarrt::api::{AppState, router_with_state};
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db;
use tempfile::TempDir;
use tower::ServiceExt;

fn save(server_name: &str, server_slogan: &str, login_disclaimer: &str) -> Request<Body> {
    save_with_theme(server_name, server_slogan, login_disclaimer, "")
}

fn save_with_theme(
    server_name: &str,
    server_slogan: &str,
    login_disclaimer: &str,
    ui_theme: &str,
) -> Request<Body> {
    save_with_appearance(server_name, server_slogan, login_disclaimer, ui_theme, "")
}

fn save_with_appearance(
    server_name: &str,
    server_slogan: &str,
    login_disclaimer: &str,
    ui_theme: &str,
    ui_appearance: &str,
) -> Request<Body> {
    save_with_layout(
        server_name,
        server_slogan,
        login_disclaimer,
        ui_theme,
        ui_appearance,
        "",
    )
}

fn save_with_layout(
    server_name: &str,
    server_slogan: &str,
    login_disclaimer: &str,
    ui_theme: &str,
    ui_appearance: &str,
    ui_layout: &str,
) -> Request<Body> {
    save_with_mode(
        server_name,
        server_slogan,
        login_disclaimer,
        ui_theme,
        ui_appearance,
        ui_layout,
        "",
    )
}

fn save_with_mode(
    server_name: &str,
    server_slogan: &str,
    login_disclaimer: &str,
    ui_theme: &str,
    ui_appearance: &str,
    ui_layout: &str,
    ui_mode: &str,
) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/api/v1/settings/general")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({
                "server_name": server_name,
                "server_slogan": server_slogan,
                "login_disclaimer": login_disclaimer,
                "ui_theme": ui_theme,
                "ui_appearance": ui_appearance,
                "ui_layout": ui_layout,
                "ui_mode": ui_mode,
            })
            .to_string(),
        ))
        .unwrap()
}

fn get() -> Request<Body> {
    Request::builder()
        .uri("/api/v1/settings/general")
        .body(Body::empty())
        .unwrap()
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap()
}

async fn test_pool() -> sqlx::SqlitePool {
    let directory = TempDir::new().unwrap();
    // Leak the directory so it outlives the test; the sqlite file must stay put.
    let path = directory.keep().join("branding.db");
    let config = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database { path },
        downloads: Downloads::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&config).await.unwrap();
    db::connect(&config).await.unwrap()
}

#[tokio::test]
async fn defaults_without_any_saved_setting() {
    let pool = test_pool().await;
    let app = router_with_state(AppState::from_pool(pool).await.unwrap());
    let got = json(app.oneshot(get()).await.unwrap()).await;
    assert_eq!(got["server_name"], "onerarrt");
    assert_eq!(got["server_slogan"], serde_json::Value::Null);
    assert_eq!(got["login_disclaimer"], serde_json::Value::Null);
}

#[tokio::test]
async fn round_trips_through_the_api_and_jellyfin_system_info() {
    let pool = test_pool().await;
    let app = router_with_state(AppState::from_pool(pool.clone()).await.unwrap());

    let saved = json(
        app.clone()
            .oneshot(save("My Media Server", "Watch anywhere", "Staff only"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(saved["server_name"], "My Media Server");
    assert_eq!(saved["server_slogan"], "Watch anywhere");
    assert_eq!(saved["login_disclaimer"], "Staff only");

    let got = json(app.clone().oneshot(get()).await.unwrap()).await;
    assert_eq!(got["server_name"], "My Media Server");

    let jellyfin = onerarrt::jellyfin::router_with_pool(pool.clone());
    let info = json(
        jellyfin
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/System/Info")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(info["ServerName"], "My Media Server");

    // The other Jellyfin endpoints report the same saved name.
    for uri in ["/System/Info/Public", "/System/Configuration"] {
        let got = json(
            jellyfin
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(got["ServerName"], "My Media Server", "{uri}");
    }

    let branding = json(
        jellyfin
            .oneshot(
                Request::builder()
                    .uri("/Branding/Configuration")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(branding["LoginDisclaimer"], "Staff only");
    assert_eq!(branding["ServerSlogan"], "Watch anywhere");

    // An empty server_name reverts to the default; the UI sends this to "unset" it.
    let cleared = json(app.clone().oneshot(save("", "", "")).await.unwrap()).await;
    assert_eq!(cleared["server_name"], "onerarrt");
    assert_eq!(cleared["server_slogan"], serde_json::Value::Null);
    assert_eq!(cleared["login_disclaimer"], serde_json::Value::Null);

    let jellyfin = onerarrt::jellyfin::router_with_pool(pool);
    let info = json(
        jellyfin
            .oneshot(
                Request::builder()
                    .uri("/System/Info")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        info["ServerName"], "onerarrt",
        "unset reverts to the default"
    );
}

#[tokio::test]
async fn ui_theme_round_trips_and_clears() {
    let pool = test_pool().await;
    let app = router_with_state(AppState::from_pool(pool).await.unwrap());

    let saved = json(
        app.clone()
            .oneshot(save_with_theme("", "", "", "Darcula"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(saved["ui_theme"], "Darcula");

    let got = json(app.clone().oneshot(get()).await.unwrap()).await;
    assert_eq!(got["ui_theme"], "Darcula");

    let cleared = json(app.oneshot(save("", "", "")).await.unwrap()).await;
    assert_eq!(cleared["ui_theme"], serde_json::Value::Null);
}

#[tokio::test]
async fn ui_appearance_round_trips_and_clears() {
    let pool = test_pool().await;
    let app = router_with_state(AppState::from_pool(pool).await.unwrap());

    let saved = json(
        app.clone()
            .oneshot(save_with_appearance("", "", "", "Nord", "light"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(saved["ui_appearance"], "light");

    let got = json(app.clone().oneshot(get()).await.unwrap()).await;
    assert_eq!(got["ui_appearance"], "light");

    let cleared = json(app.oneshot(save("", "", "")).await.unwrap()).await;
    assert_eq!(cleared["ui_appearance"], serde_json::Value::Null);
}

#[tokio::test]
async fn ui_layout_round_trips_and_clears() {
    let pool = test_pool().await;
    let app = router_with_state(AppState::from_pool(pool).await.unwrap());

    let saved = json(
        app.clone()
            .oneshot(save_with_layout("", "", "", "", "", "Streaming"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(saved["ui_layout"], "Streaming");

    let got = json(app.clone().oneshot(get()).await.unwrap()).await;
    assert_eq!(got["ui_layout"], "Streaming");

    let cleared = json(app.oneshot(save("", "", "")).await.unwrap()).await;
    assert_eq!(cleared["ui_layout"], serde_json::Value::Null);
}

#[tokio::test]
async fn ui_mode_round_trips_and_clears() {
    let pool = test_pool().await;
    let app = router_with_state(AppState::from_pool(pool).await.unwrap());

    let saved = json(
        app.clone()
            .oneshot(save_with_mode("", "", "", "", "", "", "admin"))
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(saved["ui_mode"], "admin");

    let got = json(app.clone().oneshot(get()).await.unwrap()).await;
    assert_eq!(got["ui_mode"], "admin");

    let cleared = json(app.oneshot(save("", "", "")).await.unwrap()).await;
    assert_eq!(cleared["ui_mode"], serde_json::Value::Null);
}

#[tokio::test]
async fn returns_service_unavailable_without_a_database() {
    let app = router_with_state(AppState::default());
    let res = app.oneshot(save("Name", "", "")).await.unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
}
