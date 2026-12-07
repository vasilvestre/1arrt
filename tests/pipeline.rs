#![cfg(feature = "arr")]
//! The grab-to-library state machine, driven by a fake download client and a clock
//! the test sets.

use std::sync::Mutex;

use chrono::{DateTime, Duration, Utc};
use onerarrt::config::{Config, Database, Downloads, Roots};
use onerarrt::db::{self, SqlitePool};
use onerarrt::domain::Error;
use onerarrt::download::{DownloadClient, QueueState, Torrent};
use onerarrt::pipeline::{self, Event, Library, Release};
use tempfile::TempDir;

const HASH: &str = "d050434cf9abd94cec3edb2c225c06229d401d7f";

/// Answers adds with a fixed hash and lists whatever the test puts in `torrents`.
#[derive(Default)]
struct FakeClient {
    torrents: Mutex<Vec<Torrent>>,
    removed: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl DownloadClient for FakeClient {
    async fn add(&self, _url: &str) -> Result<String, Error> {
        Ok(HASH.to_uppercase())
    }
    async fn list(&self) -> Result<Vec<Torrent>, Error> {
        Ok(self.torrents.lock().unwrap().clone())
    }
    async fn remove(&self, hash: &str, _delete_files: bool) -> Result<(), Error> {
        self.removed.lock().unwrap().push(hash.to_string());
        Ok(())
    }
}

fn torrent(name: &str, progress: f64, state: QueueState) -> Torrent {
    Torrent {
        hash: HASH.to_string(),
        name: name.to_string(),
        progress,
        state,
        eta: 0,
        size: 1,
    }
}

async fn setup() -> (TempDir, SqlitePool, Library) {
    let dir = TempDir::new().unwrap();
    let config = Config {
        bind: "127.0.0.1:0".into(),
        roots: Roots::default(),
        database: Database {
            path: dir.path().join("pipeline.db"),
        },
        downloads: Downloads::default(),
        tmdb_api_key: None,
        access: None,
        url_base: String::new(),
        completed_downloads: None,
    };
    db::migrate(&config).await.unwrap();
    let pool = db::connect(&config).await.unwrap();
    let library = Library {
        completed: dir.path().join("downloads"),
        movies: dir.path().join("movies"),
        tv: dir.path().join("tv"),
    };
    std::fs::create_dir_all(&library.completed).unwrap();
    (dir, pool, library)
}

async fn state(pool: &SqlitePool) -> (String, Option<String>) {
    sqlx::query_as("SELECT state, error FROM grabs")
        .fetch_one(pool)
        .await
        .unwrap()
}

fn release(title: &str) -> Release<'_> {
    Release {
        url: "https://indexer.test/get?id=1",
        title,
        request_id: Some(7),
        item_id: None,
    }
}

fn t0() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-07T10:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
}

#[tokio::test]
async fn a_finished_download_is_imported_and_announced() {
    let (_dir, pool, library) = setup().await;
    let events = pipeline::events();
    let mut rx = events.subscribe();
    let client = FakeClient::default();
    let name = "Some.Show.S01E02.720p.WEB-GRP.mkv";

    let (id, hash) = pipeline::grab(&pool, &events, &client, release(name), t0())
        .await
        .unwrap();
    assert_eq!(hash.as_deref(), Some(HASH), "the client's hash, lowercased");
    assert!(matches!(rx.recv().await.unwrap(), Event::Grabbed { grab, .. } if grab == id));

    *client.torrents.lock().unwrap() = vec![torrent(name, 0.4, QueueState::Downloading)];
    pipeline::tick(
        &pool,
        &events,
        &client,
        Some(&library),
        t0() + Duration::minutes(1),
    )
    .await
    .unwrap();
    assert_eq!(state(&pool).await.0, "downloading");

    std::fs::write(library.completed.join(name), b"video").unwrap();
    *client.torrents.lock().unwrap() = vec![torrent(name, 1.0, QueueState::Seeding)];
    pipeline::tick(
        &pool,
        &events,
        &client,
        Some(&library),
        t0() + Duration::minutes(2),
    )
    .await
    .unwrap();
    assert_eq!(state(&pool).await.0, "imported");
    match rx.recv().await.unwrap() {
        Event::Imported {
            files, request_id, ..
        } => {
            assert_eq!(request_id, Some(7));
            assert!(files[0].ends_with("tv/Some Show/Season 01/Some Show - S01E02.mkv"));
        }
        other => panic!("expected Imported, got {other:?}"),
    }
    let (season, episode): (i64, i64) = sqlx::query_as("SELECT season, episode FROM episodes")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((season, episode), (1, 2));
}

#[tokio::test]
async fn a_stalled_download_fails_is_blocklisted_and_removed() {
    let (_dir, pool, library) = setup().await;
    let events = pipeline::events();
    let client = FakeClient::default();
    let title = "Movie.2020.1080p-GRP";
    pipeline::grab(&pool, &events, &client, release(title), t0())
        .await
        .unwrap();
    *client.torrents.lock().unwrap() = vec![torrent(title, 0.2, QueueState::Downloading)];
    pipeline::tick(&pool, &events, &client, Some(&library), t0())
        .await
        .unwrap();

    // Still at 20 % just under the limit: keeps waiting.
    let mut rx = events.subscribe();
    let almost = t0() + pipeline::STALL_AFTER - Duration::minutes(1);
    pipeline::tick(&pool, &events, &client, Some(&library), almost)
        .await
        .unwrap();
    assert_eq!(state(&pool).await.0, "downloading");

    let past = t0() + pipeline::STALL_AFTER + Duration::minutes(1);
    pipeline::tick(&pool, &events, &client, Some(&library), past)
        .await
        .unwrap();
    let (state, error) = state(&pool).await;
    assert_eq!(state, "failed");
    assert!(error.unwrap().starts_with("stalled"));
    assert_eq!(*client.removed.lock().unwrap(), vec![HASH.to_string()]);
    let blocked: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM blacklist WHERE title = ?")
        .bind(title)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(blocked, 1);
    assert!(matches!(
        rx.recv().await.unwrap(),
        Event::Failed {
            request_id: Some(7),
            ..
        }
    ));
}

#[tokio::test]
async fn a_grab_the_client_never_lists_fails_after_a_while() {
    let (_dir, pool, library) = setup().await;
    let events = pipeline::events();
    let client = FakeClient::default();
    pipeline::grab(&pool, &events, &client, release("Lost.Release"), t0())
        .await
        .unwrap();
    pipeline::tick(
        &pool,
        &events,
        &client,
        Some(&library),
        t0() + Duration::minutes(5),
    )
    .await
    .unwrap();
    assert_eq!(state(&pool).await.0, "grabbed");
    pipeline::tick(
        &pool,
        &events,
        &client,
        Some(&library),
        t0() + pipeline::MISSING_AFTER + Duration::minutes(1),
    )
    .await
    .unwrap();
    assert_eq!(state(&pool).await.0, "failed");
    assert!(
        client.removed.lock().unwrap().is_empty(),
        "nothing to remove"
    );
}
