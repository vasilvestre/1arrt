//! Import pipeline integration tests: hardlink, copy fallback, collisions,
//! duplicate handling, dry-run, move, failure reports and history.
#![cfg(feature = "media")]

use onerarrt::domain::MediaKind;
use onerarrt::import::Mode;
use onerarrt::importer::{
    ImportMetadata, ImportRequest, ImportStatus, build_destination, import as run_import,
};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn metadata() -> ImportMetadata {
    ImportMetadata {
        title: "The Matrix".to_string(),
        year: Some(1999),
        quality_full: Some("Bluray-1080p".to_string()),
        release_group: Some("GROUP".to_string()),
        ..Default::default()
    }
}

fn write_source(dir: &TempDir, name: &str, body: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, body).unwrap();
    path
}

#[cfg(unix)]
fn inode(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).unwrap().ino()
}

#[test]
fn hardlink_preferred_creates_hardlink() {
    let dir = TempDir::new().unwrap();
    let source = write_source(&dir, "source.mkv", b"movie-bytes");
    let root = dir.path().join("library");
    let metadata = metadata();

    let request = ImportRequest::new(&source, &root, MediaKind::Movie, &metadata);
    let report = run_import(&request);

    assert_eq!(report.status, ImportStatus::Imported, "{report:?}");
    let destination = report.destination.as_ref().unwrap();
    assert!(destination.exists());
    assert_eq!(fs::read(destination).unwrap(), b"movie-bytes");
    #[cfg(unix)]
    assert_eq!(inode(&source), inode(destination), "expected a hardlink");
    assert!(source.exists());
}

#[test]
fn copy_mode_creates_independent_file() {
    let dir = TempDir::new().unwrap();
    let source = write_source(&dir, "source.mkv", b"movie-bytes");
    let root = dir.path().join("library");
    let metadata = metadata();

    let mut request = ImportRequest::new(&source, &root, MediaKind::Movie, &metadata);
    request.mode = Mode::Copy;
    let report = run_import(&request);

    assert_eq!(report.status, ImportStatus::Imported, "{report:?}");
    let destination = report.destination.as_ref().unwrap();
    assert_eq!(fs::read(destination).unwrap(), b"movie-bytes");
    #[cfg(unix)]
    assert_ne!(inode(&source), inode(destination), "expected a copy");
    assert!(source.exists());
}

#[test]
fn collision_adds_numeric_suffix() {
    let dir = TempDir::new().unwrap();
    let source = write_source(&dir, "source.mkv", b"first");
    let root = dir.path().join("library");
    let metadata = metadata();

    let first = run_import(&ImportRequest::new(
        &source,
        &root,
        MediaKind::Movie,
        &metadata,
    ));
    assert_eq!(first.status, ImportStatus::Imported);

    // Break the first hardlink before rewriting, otherwise the write would
    // also change the already imported destination.
    fs::remove_file(&source).unwrap();
    fs::write(&source, b"second").unwrap();
    let second = run_import(&ImportRequest::new(
        &source,
        &root,
        MediaKind::Movie,
        &metadata,
    ));
    assert_eq!(second.status, ImportStatus::Imported);

    let first_destination = first.destination.unwrap();
    let second_destination = second.destination.unwrap();
    assert_ne!(first_destination, second_destination);
    assert!(
        second_destination
            .file_name()
            .unwrap()
            .to_string_lossy()
            .contains(" - 2")
    );
    assert_eq!(fs::read(first_destination).unwrap(), b"first");
    assert_eq!(fs::read(second_destination).unwrap(), b"second");
}

#[test]
fn existing_destination_is_never_overwritten() {
    let dir = TempDir::new().unwrap();
    let source = write_source(&dir, "source.mkv", b"new");
    let root = dir.path().join("library");
    let metadata = metadata();
    let destination = build_destination(&root, MediaKind::Movie, &metadata, "mkv").unwrap();
    fs::create_dir_all(destination.parent().unwrap()).unwrap();
    fs::write(&destination, b"old").unwrap();

    let report = run_import(&ImportRequest::new(
        &source,
        &root,
        MediaKind::Movie,
        &metadata,
    ));

    assert_eq!(report.status, ImportStatus::Imported);
    assert_eq!(fs::read(&destination).unwrap(), b"old");
    let written = report.destination.unwrap();
    assert_ne!(written, destination);
    assert_eq!(fs::read(written).unwrap(), b"new");
}

#[test]
fn duplicate_is_trashed_and_reported() {
    let dir = TempDir::new().unwrap();
    let source = write_source(&dir, "source.mkv", b"same-bytes");
    let root = dir.path().join("library");
    let trash = dir.path().join("trash");
    let metadata = metadata();

    let first = run_import(&ImportRequest::new(
        &source,
        &root,
        MediaKind::Movie,
        &metadata,
    ));
    assert_eq!(first.status, ImportStatus::Imported);
    let destination = first.destination.unwrap();

    let mut request = ImportRequest::new(&source, &root, MediaKind::Movie, &metadata);
    request.trash_root = Some(&trash);
    let report = run_import(&request);

    assert_eq!(report.status, ImportStatus::Duplicate, "{report:?}");
    assert_eq!(report.destination, Some(destination.clone()));
    assert!(!source.exists(), "duplicate source must be trashed");
    assert!(destination.exists());
    assert!(report.reason.unwrap().contains("duplicate"));
}

#[test]
fn dry_run_writes_nothing() {
    let dir = TempDir::new().unwrap();
    let source = write_source(&dir, "source.mkv", b"bytes");
    let root = dir.path().join("library");
    let metadata = metadata();

    let mut request = ImportRequest::new(&source, &root, MediaKind::Movie, &metadata);
    request.dry_run = true;
    let report = run_import(&request);

    assert_eq!(report.status, ImportStatus::DryRun);
    assert!(report.destination.is_some());
    assert!(!report.destination.unwrap().exists());
    assert!(source.exists());
}

#[test]
fn move_mode_removes_source_only_when_requested() {
    let dir = TempDir::new().unwrap();
    let source = write_source(&dir, "source.mkv", b"bytes");
    let root = dir.path().join("library");
    let metadata = metadata();

    let mut request = ImportRequest::new(&source, &root, MediaKind::Movie, &metadata);
    request.mode = Mode::Move;
    let report = run_import(&request);

    assert_eq!(report.status, ImportStatus::Imported);
    assert!(!source.exists(), "move mode must remove the source");
    assert!(report.destination.unwrap().exists());
}

#[test]
fn failure_leaves_source_untouched_and_writes_report() {
    let dir = TempDir::new().unwrap();
    let source = write_source(&dir, "source.mkv", b"bytes");
    // A regular file used as a directory makes create_dir_all fail.
    let root = dir.path().join("not-a-directory");
    fs::write(&root, b"blocker").unwrap();
    let metadata = metadata();

    let report = run_import(&ImportRequest::new(
        &source,
        &root,
        MediaKind::Movie,
        &metadata,
    ));

    assert_eq!(report.status, ImportStatus::Failed, "{report:?}");
    assert!(report.destination.is_none());
    assert!(report.reason.is_some());
    assert!(source.exists(), "failed import must not touch the source");
    assert_eq!(fs::read(&source).unwrap(), b"bytes");
}

#[test]
fn opt_in_trash_moves_failed_download() {
    let dir = TempDir::new().unwrap();
    let source = write_source(&dir, "source.mkv", b"bytes");
    let root = dir.path().join("not-a-directory");
    fs::write(&root, b"blocker").unwrap();
    let trash = dir.path().join("trash");
    let metadata = metadata();

    let mut request = ImportRequest::new(&source, &root, MediaKind::Movie, &metadata);
    request.trash_root = Some(&trash);
    request.trash_on_failure = true;
    let report = run_import(&request);

    assert_eq!(report.status, ImportStatus::Failed, "{report:?}");
    assert!(
        !source.exists(),
        "opt-in failure trash must move the source"
    );
    assert!(report.reason.unwrap().contains("moved failed download"));
}

#[test]
fn unicode_metadata_is_preserved() {
    let dir = TempDir::new().unwrap();
    let source = write_source(&dir, "source.mkv", b"bytes");
    let root = dir.path().join("library");
    let metadata = ImportMetadata {
        title: "千と千尋の神隠し".to_string(),
        year: Some(2001),
        quality_full: Some("Bluray-1080p".to_string()),
        ..Default::default()
    };

    let report = run_import(&ImportRequest::new(
        &source,
        &root,
        MediaKind::Movie,
        &metadata,
    ));
    assert_eq!(report.status, ImportStatus::Imported);
    let destination = report.destination.unwrap();
    assert!(destination.exists());
    assert!(
        destination
            .to_string_lossy()
            .contains("千と千尋の神隠し (2001)")
    );
}

#[test]
fn multi_episode_import_path() {
    let dir = TempDir::new().unwrap();
    let source = write_source(&dir, "source.mkv", b"bytes");
    let root = dir.path().join("library");
    let metadata = ImportMetadata {
        title: "Show".to_string(),
        series_title: Some("Show".to_string()),
        season: Some(1),
        episodes: vec![1, 2],
        ..Default::default()
    };

    let report = run_import(&ImportRequest::new(
        &source,
        &root,
        MediaKind::Series,
        &metadata,
    ));
    assert_eq!(report.status, ImportStatus::Imported);
    let destination = report.destination.unwrap();
    assert!(destination.ends_with("Show/Season 01/Show - S01E01-E02.mkv"));
}

#[tokio::test]
async fn history_records_each_import() {
    use sqlx::sqlite::SqlitePoolOptions;

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../../migrations/0009_history.sql"))
        .execute(&pool)
        .await
        .unwrap();

    let dir = TempDir::new().unwrap();
    let source = write_source(&dir, "source.mkv", b"bytes");
    let root = dir.path().join("library");
    let metadata = metadata();

    let report = run_import(&ImportRequest::new(
        &source,
        &root,
        MediaKind::Movie,
        &metadata,
    ));
    assert_eq!(report.status, ImportStatus::Imported);
    let id = report.record(&pool).await.unwrap();
    assert!(id > 0);

    let (source_column, destination, mode, status): (String, Option<String>, String, String) =
        sqlx::query_as("SELECT source, destination, mode, status FROM imports WHERE id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();

    assert_eq!(source_column, source.display().to_string());
    assert_eq!(
        destination,
        Some(report.destination.unwrap().display().to_string())
    );
    assert_eq!(mode, "hardlink");
    assert_eq!(status, "imported");
}

#[tokio::test]
async fn history_records_failed_imports() {
    use sqlx::sqlite::SqlitePoolOptions;

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../../migrations/0009_history.sql"))
        .execute(&pool)
        .await
        .unwrap();

    let dir = TempDir::new().unwrap();
    let source = write_source(&dir, "source.mkv", b"bytes");
    let root = dir.path().join("not-a-directory");
    fs::write(&root, b"blocker").unwrap();
    let metadata = metadata();

    let report = run_import(&ImportRequest::new(
        &source,
        &root,
        MediaKind::Movie,
        &metadata,
    ));
    assert_eq!(report.status, ImportStatus::Failed);
    let id = report.record(&pool).await.unwrap();

    let (status, destination, reason): (String, Option<String>, Option<String>) =
        sqlx::query_as("SELECT status, destination, reason FROM imports WHERE id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "failed");
    assert!(destination.is_none());
    assert!(reason.is_some());
}

/// The grab-to-library state machine, driven by a fake download client and a clock
/// the test sets.
#[cfg(feature = "arr")]
mod pipeline {

    use std::sync::Mutex;

    use chrono::{DateTime, Duration, Utc};
    use onerarrt::config::{Config, Database, Downloads, Roots};
    use onerarrt::db::{self, SqlitePool};
    use onerarrt::domain::Error;
    use onerarrt::download::pipeline::{self, Event, Library, Release};
    use onerarrt::download::{DownloadClient, QueueState, Torrent};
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
            ..Default::default()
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

        let (id, hash) = pipeline::grab(&pool, &events, &client, release(name), &[], t0())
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
        pipeline::grab(&pool, &events, &client, release(title), &[], t0())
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
        pipeline::grab(&pool, &events, &client, release("Lost.Release"), &[], t0())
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

    #[tokio::test]
    async fn an_import_missing_a_required_audio_language_is_refused() {
        let ffmpeg = std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .map(|out| out.status.success())
            .unwrap_or(false);
        if !ffmpeg {
            return;
        }
        let (_dir, pool, library) = setup().await;
        let events = pipeline::events();
        let client = FakeClient::default();
        let name = "Movie.2020.1080p.WEB-DL.x264-GRP.mp4";
        // A real file with a single English track, so the probe has something
        // to read.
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
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-metadata:s:a:0",
                "language=eng",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(library.completed.join(name))
            .status()
            .unwrap();
        assert!(status.success());

        let required = vec!["en".to_string(), "es-419".to_string()];
        pipeline::grab(&pool, &events, &client, release(name), &required, t0())
            .await
            .unwrap();
        *client.torrents.lock().unwrap() = vec![torrent(name, 1.0, QueueState::Seeding)];
        pipeline::tick(
            &pool,
            &events,
            &client,
            Some(&library),
            t0() + Duration::minutes(1),
        )
        .await
        .unwrap();

        let (state, error) = state(&pool).await;
        assert_eq!(state, "failed");
        assert!(
            error.unwrap().contains("missing required audio: es-419"),
            "the refusal names the missing language"
        );
        // The refused file stays in the download folder so you can inspect it.
        assert!(client.removed.lock().unwrap().is_empty());
        let blocked: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM blacklist WHERE title = ?")
            .bind(name)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(blocked, 1);
        assert!(
            !library.movies.exists(),
            "nothing is filed when the audio check refuses the file"
        );
    }
}
