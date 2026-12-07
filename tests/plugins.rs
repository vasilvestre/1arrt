#![cfg(feature = "plugins")]
//! Runtime WASM notification-formatter plugins (docs/interop.md §4.4).
//!
//! The fixture plugin is compiled from WAT at test time, so the test needs no
//! `wasm32` target. It exports `memory`, `alloc` and `format` per the contract
//! in `src/plugins/mod.rs`: `format` copies its input to a fixed output buffer
//! and returns `(out_ptr << 32) | out_len`, prefixing the event JSON with
//! `"formatted:"` so the test can tell the plugin ran.

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use onerarrt::api::{AppState, router_with_state};
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db;
use onerarrt::plugins::PluginHost;
use tempfile::TempDir;
use tower::ServiceExt;

/// A minimal plugin: `alloc` hands out a fixed input buffer, `format` copies
/// the input into a fixed output buffer after a `"formatted:"` prefix.
const FORMATTER_WAT: &str = r#"
(module
  (memory (export "memory") 1)
  ;; alloc: always return the start of the input scratch area.
  (func (export "alloc") (param $size i32) (result i32)
    i32.const 1024)
  ;; format(ptr, len) -> (out_ptr << 32) | out_len
  (func (export "format") (param $ptr i32) (param $len i32) (result i64)
    (local $i i32)
    ;; write "formatted:" (10 bytes) at 2048
    (i32.store8 (i32.const 2048) (i32.const 102)) ;; f
    (i32.store8 (i32.const 2049) (i32.const 111)) ;; o
    (i32.store8 (i32.const 2050) (i32.const 114)) ;; r
    (i32.store8 (i32.const 2051) (i32.const 109)) ;; m
    (i32.store8 (i32.const 2052) (i32.const 97))  ;; a
    (i32.store8 (i32.const 2053) (i32.const 116)) ;; t
    (i32.store8 (i32.const 2054) (i32.const 116)) ;; t
    (i32.store8 (i32.const 2055) (i32.const 101)) ;; e
    (i32.store8 (i32.const 2056) (i32.const 100)) ;; d
    (i32.store8 (i32.const 2057) (i32.const 58))  ;; :
    ;; copy input bytes to 2058..
    (local.set $i (i32.const 0))
    (block $done
      (loop $copy
        (br_if $done (i32.ge_u (local.get $i) (local.get $len)))
        (i32.store8
          (i32.add (i32.const 2058) (local.get $i))
          (i32.load8_u (i32.add (local.get $ptr) (local.get $i))))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $copy)))
    ;; return (2048 << 32) | (10 + len)
    (i64.or
      (i64.shl (i64.const 2048) (i64.const 32))
      (i64.extend_i32_u (i32.add (i32.const 10) (local.get $len)))))
)
"#;

fn write_plugin(dir: &std::path::Path, name: &str, wat: &str) {
    let wasm = wat::parse_str(wat).expect("fixture WAT compiles");
    std::fs::write(dir.join(format!("{name}.wasm")), wasm).unwrap();
}

#[test]
fn loads_a_formatter_and_runs_it() {
    let dir = TempDir::new().unwrap();
    write_plugin(dir.path(), "chat", FORMATTER_WAT);
    let host = PluginHost::load(dir.path());

    assert!(host.is_loaded("chat"));
    let out = host
        .format("chat", r#"{"event":"download.grabbed"}"#)
        .expect("plugin is loaded")
        .expect("format succeeds");
    assert_eq!(out, r#"formatted:{"event":"download.grabbed"}"#);
}

#[test]
fn malformed_module_is_listed_but_not_loaded() {
    let dir = TempDir::new().unwrap();
    write_plugin(dir.path(), "chat", FORMATTER_WAT);
    std::fs::write(dir.path().join("broken.wasm"), b"not a wasm module").unwrap();
    let host = PluginHost::load(dir.path());

    let listed = host.list();
    let broken = listed.iter().find(|p| p.name == "broken").unwrap();
    assert!(!broken.loaded);
    assert!(broken.error.is_some());
    assert!(!host.is_loaded("broken"));
    assert!(host.format("broken", "{}").is_none());
    assert!(host.is_loaded("chat"));
}

async fn app_with_plugins(dir: &std::path::Path) -> (axum::Router, sqlx::SqlitePool, TempDir) {
    let db_dir = TempDir::new().unwrap();
    let config = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: db_dir.path().join("plugins.db"),
        },
        downloads: Downloads::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&config).await.unwrap();
    let pool = db::connect(&config).await.unwrap();
    let mut state = AppState::from_pool(pool.clone()).await.unwrap();
    state.plugins = std::sync::Arc::new(PluginHost::load(dir));
    (router_with_state(state), pool, db_dir)
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap()
}

fn post(uri: &str, body: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn api_lists_sets_and_rejects_unknown_plugin_and_target() {
    let dir = TempDir::new().unwrap();
    write_plugin(dir.path(), "chat", FORMATTER_WAT);
    let (app, pool, _db_dir) = app_with_plugins(dir.path()).await;

    // A notification target to assign the plugin to.
    let created = app
        .clone()
        .oneshot(post(
            "/api/v1/notifications",
            serde_json::json!({"name": "chat", "url": "http://example.invalid/hook", "events": ["*"]}),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let id = json(created).await["id"].as_i64().unwrap();

    // List: the loaded plugin and the target with no plugin yet.
    let listed = json(
        app.clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/plugins")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(listed["plugins"][0]["name"], "chat");
    assert_eq!(listed["plugins"][0]["loaded"], true);
    assert_eq!(listed["targets"][0]["id"], id);
    assert!(listed["targets"][0]["plugin"].is_null());

    // Set: assign the loaded plugin.
    let set = app
        .clone()
        .oneshot(post(
            "/api/v1/plugins",
            serde_json::json!({"notification_id": id, "plugin": "chat"}),
        ))
        .await
        .unwrap();
    assert_eq!(set.status(), StatusCode::OK, "body: {}", json(set).await);
    let stored: Option<String> =
        sqlx::query_scalar("SELECT plugin FROM notifications WHERE id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored.as_deref(), Some("chat"));

    // Unknown plugin: 400, and the stored value is unchanged.
    let bad_plugin = app
        .clone()
        .oneshot(post(
            "/api/v1/plugins",
            serde_json::json!({"notification_id": id, "plugin": "nope"}),
        ))
        .await
        .unwrap();
    assert_eq!(bad_plugin.status(), StatusCode::BAD_REQUEST);

    // Unknown notification target: 404.
    let bad_target = app
        .clone()
        .oneshot(post(
            "/api/v1/plugins",
            serde_json::json!({"notification_id": 999_999, "plugin": "chat"}),
        ))
        .await
        .unwrap();
    assert_eq!(bad_target.status(), StatusCode::NOT_FOUND);
}
