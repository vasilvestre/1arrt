use axum::body::Body;
use axum::http::{Request, StatusCode};
use onerarrt::config::{Config, Database, Roots};
use onerarrt::db;
use onerarrt::jellyfin;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

async fn test_pool() -> (TempDir, sqlx::SqlitePool) {
    let dir = TempDir::new().unwrap();
    let cfg = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: dir.path().join("onerarrt.db"),
        },
        downloads: Default::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&cfg).await.unwrap();
    let pool = db::connect(&cfg).await.unwrap();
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

async fn body_json(res: axum::http::Response<Body>) -> Value {
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

async fn create_group(app: &axum::Router, session: &str) -> String {
    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/New",
            json!({"SessionId": session, "GroupName": "movie night"}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    body_json(res).await["GroupId"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn group_state(pool: &sqlx::SqlitePool, group_id: &str) -> Option<(i64, i64)> {
    sqlx::query_as::<_, (i64, i64)>(
        "SELECT position_ticks, is_paused FROM sync_play_groups WHERE id = ?",
    )
    .bind(group_id)
    .fetch_optional(pool)
    .await
    .unwrap()
}

/// Read the bus until the event of `message_type` arrives; state and group
/// updates share the same broadcast channel as the commands.
async fn recv_until(
    rx: &mut tokio::sync::broadcast::Receiver<jellyfin::Event>,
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

#[tokio::test]
async fn create_join_and_leave_persist_membership() {
    let (_dir, pool) = test_pool().await;
    let app = jellyfin::router_with_pool(pool.clone());

    let group_id = create_group(&app, "sess-1").await;

    for session in ["sess-2", "sess-3"] {
        let res = app
            .clone()
            .oneshot(post_json(
                "/SyncPlay/Join",
                json!({"GroupId": group_id, "SessionId": session}),
            ))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
    }

    let members: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sync_play_group_members WHERE group_id = ?")
            .bind(&group_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(members, 3);

    // A fresh router over the same pool still sees the group: state is in SQLite.
    let app = jellyfin::router_with_pool(pool.clone());
    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/Join",
            json!({"GroupId": group_id, "SessionId": "sess-4"}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);

    for session in ["sess-1", "sess-2", "sess-3", "sess-4"] {
        let res = app
            .clone()
            .oneshot(post_json(
                "/SyncPlay/Leave",
                json!({"GroupId": group_id, "SessionId": session}),
            ))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
    }

    assert_eq!(
        group_state(&pool, &group_id).await,
        None,
        "empty group removed"
    );

    let res = app
        .oneshot(post_json(
            "/SyncPlay/Join",
            json!({"GroupId": group_id, "SessionId": "sess-5"}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

/// Drop everything already queued so the next assertion reads a fresh fan-out.
fn drain(rx: &mut tokio::sync::broadcast::Receiver<jellyfin::Event>) {
    while rx.try_recv().is_ok() {}
}

#[tokio::test]
async fn pause_unpause_and_seek_persist_and_fan_out() {
    let (_dir, pool) = test_pool().await;
    let (tx, mut rx) = tokio::sync::broadcast::channel(16);
    let app = jellyfin::router_with_pool_events(pool.clone(), tx);

    let group_id = create_group(&app, "sess-1").await;
    let _ = recv_until(&mut rx, "SyncPlayGroupUpdate").await; // GroupJoined

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/Join",
            json!({"GroupId": group_id, "SessionId": "sess-2"}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let _ = recv_until(&mut rx, "SyncPlayGroupUpdate").await; // GroupJoined
    let _ = recv_until(&mut rx, "SyncPlayGroupUpdate").await; // UserJoined

    drain(&mut rx);

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/Pause",
            json!({"GroupId": group_id, "SessionId": "sess-1", "PositionTicks": 12345}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(group_state(&pool, &group_id).await, Some((12345, 1)));
    let event = recv_until(&mut rx, "SyncPlayCommand").await;
    assert_eq!(event["Data"]["Command"], "Pause");
    assert_eq!(event["Data"]["GroupId"], group_id);
    assert_eq!(event["Data"]["PositionTicks"], 12345);

    drain(&mut rx);

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/Unpause",
            json!({"GroupId": group_id, "SessionId": "sess-2", "PositionTicks": 12345}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(group_state(&pool, &group_id).await, Some((12345, 0)));
    assert_eq!(
        recv_until(&mut rx, "SyncPlayCommand").await["Data"]["Command"],
        "Unpause"
    );

    drain(&mut rx);

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/Seek",
            json!({"GroupId": group_id, "SessionId": "sess-2", "PositionTicks": 99999}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(group_state(&pool, &group_id).await, Some((99999, 0)));
    let event = recv_until(&mut rx, "SyncPlayCommand").await;
    assert_eq!(event["Data"]["Command"], "Seek");
    assert_eq!(event["Data"]["PositionTicks"], 99999);
}

#[tokio::test]
async fn unknown_group_is_rejected() {
    let (_dir, pool) = test_pool().await;
    let app = jellyfin::router_with_pool(pool);

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/Join",
            json!({"GroupId": "does-not-exist", "SessionId": "sess-1"}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    let res = app
        .clone()
        .oneshot(post_json(
            "/SyncPlay/Pause",
            json!({"GroupId": "does-not-exist", "SessionId": "sess-1"}),
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    let res = app
        .oneshot(post_json("/SyncPlay/Join", json!({"SessionId": "sess-1"})))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}
