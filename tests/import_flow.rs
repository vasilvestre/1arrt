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
    sqlx::raw_sql(include_str!("../migrations/0009_history.sql"))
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
    sqlx::raw_sql(include_str!("../migrations/0009_history.sql"))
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
