//! SyncPlay protocol tests.

use super::*;
use crate::config::{Config, Database, Downloads, Roots};
use axum::body::Body;
use axum::http::Request;
use tempfile::TempDir;
use tower::ServiceExt;

async fn test_pool() -> (TempDir, SqlitePool) {
    let dir = TempDir::new().unwrap();
    let cfg = Config {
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
    };
    crate::db::migrate(&cfg).await.unwrap();
    let pool = crate::db::connect(&cfg).await.unwrap();
    (dir, pool)
}

fn post_json(uri: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap()
}

async fn json_body(res: Response) -> Value {
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

async fn recv_until(
    rx: &mut tokio::sync::broadcast::Receiver<crate::jellyfin::Event>,
    message_type: &str,
) -> Value {
    loop {
        let event = tokio::time::timeout(std::time::Duration::from_secs(1), rx.recv())
            .await
            .expect("event arrived")
            .expect("bus alive");
        if event.value["MessageType"] == message_type {
            return event.value;
        }
    }
}

/// Queue validation requires the item to exist in the library.
async fn seed_items(pool: &SqlitePool, ids: &[&str]) {
    for id in ids {
        sqlx::query(
            "INSERT INTO media_items (id, kind, title, path, size, mtime) \
                 VALUES (?, 'Movie', ?, ?, 0, '')",
        )
        .bind(id)
        .bind(id)
        .bind(format!("/library/{id}.mkv"))
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn create_group(app: &axum::Router, session: &str) -> String {
    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/New",
            json!({ "GroupName": "movie night", "SessionId": session }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    json_body(res).await["GroupId"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn new_group_returns_group_info_and_broadcasts_group_joined() {
    let (_dir, pool) = test_pool().await;
    let (tx, mut rx) = tokio::sync::broadcast::channel(16);
    let app =
        crate::jellyfin::router_with_state(JellyfinState::with_events(Some(pool.clone()), tx));

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/New",
            json!({ "GroupName": "movie night", "SessionId": "sess-a" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let info = json_body(res).await;
    assert_eq!(info["GroupName"], "movie night");
    assert_eq!(info["State"], "Idle");
    assert_eq!(info["Participants"], json!(["sess-a"]));
    assert!(info["LastUpdatedAt"].is_string());

    let event = rx.recv().await.unwrap().value;
    assert_eq!(event["MessageType"], "SyncPlayGroupUpdate");
    assert_eq!(event["Data"]["Type"], "GroupJoined");
    assert_eq!(event["Data"]["GroupId"], info["GroupId"]);
    assert_eq!(event["Data"]["Data"]["Participants"], json!(["sess-a"]));
}

#[tokio::test]
async fn a_token_names_the_session_and_leave_needs_no_body() {
    let (_dir, pool) = test_pool().await;
    let token = "token-abc";
    let state = JellyfinState::new(Some(pool.clone()));
    state
        .tokens
        .lock()
        .unwrap()
        .insert(token.to_string(), "user-1".to_string());
    let app = crate::jellyfin::router_with_state(state);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/SyncPlay/New")
                .header("content-type", "application/json")
                .header("X-Emby-Token", token)
                .body(Body::from(
                    serde_json::to_vec(&json!({ "GroupName": "group" })).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let info = json_body(res).await;
    let group_id = info["GroupId"].as_str().unwrap().to_string();

    // Jellyfin Web sends no SessionId on Leave: the token identifies it.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/SyncPlay/Leave")
                .header("X-Emby-Token", token)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(load_group(&pool, &group_id).await.map(|g| g.id), None);
    let _ = app;
}

#[tokio::test]
async fn pause_broadcasts_a_sync_play_command_with_emitted_at() {
    let (_dir, pool) = test_pool().await;
    let (tx, mut rx) = tokio::sync::broadcast::channel(16);
    let app =
        crate::jellyfin::router_with_state(JellyfinState::with_events(Some(pool.clone()), tx));
    let group_id = create_group(&app, "sess-a").await;
    let _ = recv_until(&mut rx, "SyncPlayGroupUpdate").await;

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/Pause",
            json!({ "GroupId": group_id, "SessionId": "sess-a", "PositionTicks": 12345 }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    let command = recv_until(&mut rx, "SyncPlayCommand").await;
    assert_eq!(command["Data"]["Command"], "Pause");
    assert_eq!(command["Data"]["GroupId"], group_id);
    assert_eq!(command["Data"]["PositionTicks"], 12345);
    assert!(command["Data"]["EmittedAt"].is_string());
    assert!(command["Data"]["PlaylistItemId"].is_string());

    let group = load_group(&pool, &group_id).await.unwrap();
    assert!(group.is_paused);
    assert_eq!(group.position_ticks, 12345);
}

#[tokio::test]
async fn a_new_queue_starts_playback_and_broadcasts_the_playlist() {
    let (_dir, pool) = test_pool().await;
    let (tx, mut rx) = tokio::sync::broadcast::channel(16);
    let app =
        crate::jellyfin::router_with_state(JellyfinState::with_events(Some(pool.clone()), tx));
    let group_id = create_group(&app, "sess-a").await;
    let _ = recv_until(&mut rx, "SyncPlayGroupUpdate").await;
    seed_items(&pool, &["item-1", "item-2"]).await;

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/SetNewQueue",
            json!({
                "GroupId": group_id,
                "SessionId": "sess-a",
                "PlayingQueue": ["item-1", "item-2"],
                "PlayingItemPosition": 1,
                "StartPositionTicks": 500
            }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    let queue = recv_until(&mut rx, "SyncPlayGroupUpdate").await;
    assert_eq!(queue["Data"]["Type"], "PlayQueue");
    assert_eq!(queue["Data"]["Data"]["Reason"], "NewPlaylist");
    assert_eq!(queue["Data"]["Data"]["PlayingItemIndex"], 1);
    assert_eq!(queue["Data"]["Data"]["StartPositionTicks"], 500);
    assert_eq!(queue["Data"]["Data"]["Playlist"][0]["ItemId"], "item-1");

    let command = recv_until(&mut rx, "SyncPlayCommand").await;
    assert_eq!(command["Data"]["Command"], "Unpause");

    let group = load_group(&pool, &group_id).await.unwrap();
    assert_eq!(group.item_id.as_deref(), Some("item-2"));
    assert!(!group.is_paused);
}

#[tokio::test]
async fn next_item_wraps_only_with_repeat_all() {
    let (_dir, pool) = test_pool().await;
    let app = crate::jellyfin::router_with_pool(pool.clone());
    let group_id = create_group(&app, "sess-a").await;

    seed_items(&pool, &["item-1", "item-2", "item-3"]).await;

    app.clone()
        .oneshot(post_json(
            "/SyncPlay/SetNewQueue",
            json!({
                "GroupId": group_id,
                "SessionId": "sess-a",
                "PlayingQueue": ["item-1", "item-2", "item-3"],
                "PlayingItemPosition": 2
            }),
        ))
        .await
        .unwrap();

    // At the last item with RepeatNone, Next keeps the last item.
    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/NextItem",
            json!({ "GroupId": group_id, "SessionId": "sess-a" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        load_group(&pool, &group_id)
            .await
            .unwrap()
            .item_id
            .as_deref(),
        Some("item-3")
    );

    app.clone()
        .oneshot(post_json(
            "/SyncPlay/SetRepeatMode",
            json!({ "GroupId": group_id, "SessionId": "sess-a", "Mode": "RepeatAll" }),
        ))
        .await
        .unwrap();
    app.clone()
        .oneshot(post_json(
            "/SyncPlay/NextItem",
            json!({ "GroupId": group_id, "SessionId": "sess-a" }),
        ))
        .await
        .unwrap();
    assert_eq!(
        load_group(&pool, &group_id)
            .await
            .unwrap()
            .item_id
            .as_deref(),
        Some("item-1")
    );

    // Removing the playing item moves the index to what now occupies it.
    let queue = load_queue(&pool, &group_id).await;
    app.clone()
        .oneshot(post_json(
            "/SyncPlay/RemoveFromPlaylist",
            json!({
                "GroupId": group_id,
                "SessionId": "sess-a",
                "PlaylistItemIds": [queue[0].0.clone()]
            }),
        ))
        .await
        .unwrap();
    let group = load_group(&pool, &group_id).await.unwrap();
    assert_eq!(group.item_id.as_deref(), Some("item-2"));
    assert_eq!(group.playing_index, 0);
}

#[tokio::test]
async fn a_member_that_stops_calling_is_forgotten() {
    let (_dir, pool) = test_pool().await;
    let app = crate::jellyfin::router_with_pool(pool.clone());
    let group_id = create_group(&app, "sess-a").await;

    sqlx::query("UPDATE sync_play_group_members SET last_seen = ? WHERE group_id = ?")
        .bind(now_secs() - PRESENCE_TTL - 1)
        .bind(&group_id)
        .execute(&pool)
        .await
        .unwrap();

    // Any request sweeps; List is the cheapest one a client can make.
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/SyncPlay/List")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json_body(res).await, json!([]));
    assert!(load_group(&pool, &group_id).await.is_none());
}

#[tokio::test]
async fn a_buffering_member_holds_the_group_until_ready() {
    let (_dir, pool) = test_pool().await;
    let (tx, mut rx) = tokio::sync::broadcast::channel(32);
    let app =
        crate::jellyfin::router_with_state(JellyfinState::with_events(Some(pool.clone()), tx));
    seed_items(&pool, &["item-1"]).await;
    let group_id = create_group(&app, "sess-a").await;
    let _ = recv_until(&mut rx, "SyncPlayGroupUpdate").await;
    app.clone()
        .oneshot(post_json(
            "/SyncPlay/Join",
            json!({ "GroupId": group_id, "SessionId": "sess-b" }),
        ))
        .await
        .unwrap();

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/SetNewQueue",
            json!({
                "GroupId": group_id,
                "SessionId": "sess-a",
                "PlayingQueue": ["item-1"],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/Buffering",
            json!({
                "GroupId": group_id,
                "SessionId": "sess-b",
                "IsPlaying": true,
                "PlaylistItemId": "item-1",
            }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let group = load_group(&pool, &group_id).await.unwrap();
    assert_eq!(group.state(), "Waiting");

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/Ready",
            json!({ "GroupId": group_id, "SessionId": "sess-b" }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let group = load_group(&pool, &group_id).await.unwrap();
    assert_eq!(group.state(), "Playing");
}

#[tokio::test]
async fn ignore_wait_takes_a_buffering_member_out_of_the_wait() {
    let (_dir, pool) = test_pool().await;
    let (tx, mut rx) = tokio::sync::broadcast::channel(32);
    let app =
        crate::jellyfin::router_with_state(JellyfinState::with_events(Some(pool.clone()), tx));
    seed_items(&pool, &["item-1"]).await;
    let group_id = create_group(&app, "sess-a").await;
    let _ = recv_until(&mut rx, "SyncPlayGroupUpdate").await;

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/SetNewQueue",
            json!({
                "GroupId": group_id,
                "SessionId": "sess-a",
                "PlayingQueue": ["item-1"],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    app.clone()
        .oneshot(post_json(
            "/SyncPlay/Buffering",
            json!({ "GroupId": group_id, "SessionId": "sess-a", "IsPlaying": true }),
        ))
        .await
        .unwrap();
    assert_eq!(
        load_group(&pool, &group_id).await.unwrap().state(),
        "Waiting"
    );

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/SetIgnoreWait",
            json!({ "GroupId": group_id, "SessionId": "sess-a", "IgnoreWait": true }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        load_group(&pool, &group_id).await.unwrap().state(),
        "Playing"
    );
}

#[tokio::test]
async fn ping_moves_when_ahead_of_emitted_at() {
    let (_dir, pool) = test_pool().await;
    let (tx, mut rx) = tokio::sync::broadcast::channel(32);
    let app =
        crate::jellyfin::router_with_state(JellyfinState::with_events(Some(pool.clone()), tx));
    let group_id = create_group(&app, "sess-a").await;
    let _ = recv_until(&mut rx, "SyncPlayGroupUpdate").await;

    app.clone()
        .oneshot(post_json(
            "/SyncPlay/Ping",
            json!({ "GroupId": group_id, "SessionId": "sess-a", "Ping": 750 }),
        ))
        .await
        .unwrap();
    app.clone()
        .oneshot(post_json(
            "/SyncPlay/Pause",
            json!({ "GroupId": group_id, "SessionId": "sess-a" }),
        ))
        .await
        .unwrap();

    let command = recv_until(&mut rx, "SyncPlayCommand").await;
    let when =
        chrono::DateTime::parse_from_rfc3339(command["Data"]["When"].as_str().unwrap()).unwrap();
    let emitted =
        chrono::DateTime::parse_from_rfc3339(command["Data"]["EmittedAt"].as_str().unwrap())
            .unwrap();
    assert!((when - emitted).num_milliseconds() >= 700);
}

#[tokio::test]
async fn an_unknown_item_is_refused_with_library_access_denied() {
    let (_dir, pool) = test_pool().await;
    let (tx, mut rx) = tokio::sync::broadcast::channel(32);
    let app =
        crate::jellyfin::router_with_state(JellyfinState::with_events(Some(pool.clone()), tx));
    let group_id = create_group(&app, "sess-a").await;
    let _ = recv_until(&mut rx, "SyncPlayGroupUpdate").await;

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/SetNewQueue",
            json!({
                "GroupId": group_id,
                "SessionId": "sess-a",
                "PlayingQueue": ["missing-item"],
            }),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let event = rx.recv().await.unwrap();
    assert_eq!(event.target.as_deref(), Some("sess-a"));
    assert_eq!(event.value["Data"]["Type"], "LibraryAccessDenied");
}

#[tokio::test]
async fn closing_a_session_drops_its_membership() {
    let (_dir, pool) = test_pool().await;
    let (tx, _rx) = tokio::sync::broadcast::channel(32);
    let state = JellyfinState::with_events(Some(pool.clone()), tx);
    let app = crate::jellyfin::router_with_state(state.clone());
    let group_id = create_group(&app, "sess-a").await;
    app.clone()
        .oneshot(post_json(
            "/SyncPlay/Join",
            json!({ "GroupId": group_id, "SessionId": "sess-b" }),
        ))
        .await
        .unwrap();

    drop_session(&state, "sess-b").await;

    assert_eq!(participants(&pool, &group_id).await, vec!["sess-a"]);
}
