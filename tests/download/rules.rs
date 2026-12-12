//! Torrent-lifecycle rules: pure evaluation, the manual run endpoint, and the
//! background `run_torrent_rules` path, all against a wiremock qBittorrent.

use onerarrt::api::downloads::torrent_rules::{
    Conditions, TorrentRule, matches, run_torrent_rules,
};
use onerarrt::download::Torrent;
use sqlx::sqlite::SqlitePoolOptions;
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const DAY: i64 = 86_400;

fn torrent(
    hash: &str,
    added_on: i64,
    completion_on: i64,
    seeding_time: i64,
    ratio: f64,
) -> Torrent {
    Torrent {
        hash: hash.to_string(),
        name: format!("torrent-{hash}"),
        progress: 1.0,
        state: onerarrt::download::QueueState::Seeding,
        eta: 0,
        size: 1000,
        added_on,
        completion_on,
        seeding_time,
        ratio,
        dlspeed: 0,
        seeds: 0,
    }
}

fn rule(conditions: Conditions, action: &str) -> TorrentRule {
    TorrentRule {
        id: 1,
        name: "test rule".to_string(),
        conditions,
        action: action.to_string(),
        action_param: None,
        enabled: true,
        download_client: None,
    }
}

#[test]
fn empty_conditions_match_nothing() {
    let r = rule(Conditions::default(), "pause");
    let t = torrent("a", 0, 0, 0, 0.0);
    assert!(!matches(&r, &t, 1_000_000));
}

#[test]
fn older_than_days() {
    let now = 100 * DAY;
    let r = rule(
        Conditions {
            older_than_days: Some(30),
            ..Default::default()
        },
        "pause",
    );
    assert!(matches(&r, &torrent("a", now - 40 * DAY, 0, 0, 0.0), now));
    assert!(!matches(&r, &torrent("b", now - 10 * DAY, 0, 0, 0.0), now));
    // Unknown added_on never matches.
    assert!(!matches(&r, &torrent("c", 0, 0, 0, 0.0), now));
}

#[test]
fn completed_before_days() {
    let now = 100 * DAY;
    let r = rule(
        Conditions {
            completed_before_days: Some(7),
            ..Default::default()
        },
        "delete",
    );
    assert!(matches(&r, &torrent("a", 0, now - 10 * DAY, 0, 0.0), now));
    assert!(!matches(&r, &torrent("b", 0, now - 2 * DAY, 0, 0.0), now));
    // Not completed yet.
    assert!(!matches(&r, &torrent("c", 0, -1, 0, 0.0), now));
}

#[test]
fn seeding_time_hours() {
    let now = 100 * DAY;
    let r = rule(
        Conditions {
            seeding_time_hours: Some(48),
            ..Default::default()
        },
        "pause",
    );
    assert!(matches(&r, &torrent("a", 0, 0, 50 * 3_600, 0.0), now));
    assert!(!matches(&r, &torrent("b", 0, 0, 10 * 3_600, 0.0), now));
}

#[test]
fn ratio_at_least() {
    let now = 100 * DAY;
    let r = rule(
        Conditions {
            ratio_at_least: Some(2.0),
            ..Default::default()
        },
        "pause",
    );
    assert!(matches(&r, &torrent("a", 0, 0, 0, 2.5), now));
    assert!(!matches(&r, &torrent("b", 0, 0, 0, 1.5), now));
}

#[test]
fn conditions_and_together() {
    let now = 100 * DAY;
    let r = rule(
        Conditions {
            older_than_days: Some(30),
            ratio_at_least: Some(2.0),
            ..Default::default()
        },
        "pause",
    );
    // Old but low ratio: no match.
    assert!(!matches(&r, &torrent("a", now - 40 * DAY, 0, 0, 1.0), now));
    // High ratio but young: no match.
    assert!(!matches(&r, &torrent("b", now - 5 * DAY, 0, 0, 3.0), now));
    // Both hold: match.
    assert!(matches(&r, &torrent("c", now - 40 * DAY, 0, 0, 3.0), now));
}

fn login_mock() -> Mock {
    Mock::given(method("POST"))
        .and(path("/api/v2/auth/login"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Set-Cookie", "SID=abc123; HttpOnly; path=/")
                .set_body_string("Ok."),
        )
}

fn info_mock(body: &'static str) -> Mock {
    Mock::given(method("GET"))
        .and(path("/api/v2/torrents/info"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("Content-Type", "application/json")
                .set_body_string(body),
        )
}

/// Two torrents: `old` matches a 30-day rule, `young` does not.
const TWO_TORRENTS: &str = r#"[
    {"hash":"old","name":"Old","progress":1.0,"state":"uploading","eta":0,"size":1000,
     "added_on":1000000,"completion_on":1000000,"seeding_time":999999,"ratio":3.0},
    {"hash":"young","name":"Young","progress":1.0,"state":"uploading","eta":0,"size":1000,
     "added_on":9999999999,"completion_on":9999999999,"seeding_time":10,"ratio":0.1}
]"#;

async fn pool_with_rule(
    server: &MockServer,
    action: &str,
    param: Option<&str>,
) -> sqlx::SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../../migrations/0067_torrent_rules.sql"))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE download_clients (id INTEGER PRIMARY KEY, kind TEXT, name TEXT, url TEXT, username TEXT, password TEXT, save_path TEXT, category TEXT, tags TEXT, webhook_token TEXT, proxy_token TEXT);",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO download_clients (kind, name, url, username, password) VALUES ('qbittorrent', 'qbit', ?, 'admin', 'secret')")
        .bind(server.uri())
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO torrent_rules (name, conditions, action, action_param, enabled) VALUES ('old', '{\"older_than_days\":30}', ?, ?, 1)")
        .bind(action)
        .bind(param)
        .execute(&pool)
        .await
        .unwrap();
    pool
}

#[tokio::test]
async fn run_torrent_rules_pauses_only_matching_torrent() {
    let server = MockServer::start().await;
    login_mock().mount(&server).await;
    info_mock(TWO_TORRENTS).mount(&server).await;
    Mock::given(method("POST"))
        .and(path("/api/v2/torrents/pause"))
        .and(body_string_contains("hashes=old"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let pool = pool_with_rule(&server, "pause", None).await;
    let applied = run_torrent_rules(&pool).await.expect("run succeeds");

    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0].hash, "old");
    assert_eq!(applied[0].action, "pause");
}

#[tokio::test]
async fn run_torrent_rules_tags_matching_torrent() {
    let server = MockServer::start().await;
    login_mock().mount(&server).await;
    info_mock(TWO_TORRENTS).mount(&server).await;
    Mock::given(method("POST"))
        .and(path("/api/v2/torrents/addTags"))
        .and(body_string_contains("hashes=old"))
        .and(body_string_contains("tags=archive"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let pool = pool_with_rule(&server, "tag", Some("archive")).await;
    let applied = run_torrent_rules(&pool).await.expect("run succeeds");

    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0].action_param.as_deref(), Some("archive"));
}

#[tokio::test]
async fn run_torrent_rules_deletes_without_files() {
    let server = MockServer::start().await;
    login_mock().mount(&server).await;
    info_mock(TWO_TORRENTS).mount(&server).await;
    Mock::given(method("POST"))
        .and(path("/api/v2/torrents/delete"))
        .and(body_string_contains("hashes=old"))
        .and(body_string_contains("deleteFiles=false"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let pool = pool_with_rule(&server, "delete", None).await;
    let applied = run_torrent_rules(&pool).await.expect("run succeeds");

    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0].hash, "old");
}
