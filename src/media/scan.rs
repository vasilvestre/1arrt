use crate::config::Config;
use crate::db::SqlitePool;
use crate::domain::{Error, MediaItem, MediaKind};
use chrono::Utc;
use sqlx::Row;
use std::path::Path;
use walkdir::WalkDir;

pub async fn run(pool: &SqlitePool, cfg: &Config, full: bool) -> Result<(), Error> {
    run_with_progress(pool, cfg, full, None).await
}

pub async fn run_with_progress(
    pool: &SqlitePool,
    cfg: &Config,
    _full: bool,
    progress: Option<tokio::sync::broadcast::Sender<crate::domain::ScanProgress>>,
) -> Result<(), Error> {
    let mut files_seen = 0i64;
    let mut files_changed = 0i64;
    let started = Utc::now().to_rfc3339();
    let run_id: i64 =
        sqlx::query("INSERT INTO scan_runs (started_at, status) VALUES (?, 'running')")
            .bind(&started)
            .execute(pool)
            .await
            .map_err(|e| Error::Db(e.to_string()))?
            .last_insert_rowid();

    if let Some(tx) = &progress {
        let _ = tx.send(crate::domain::ScanProgress {
            files_seen: 0,
            files_changed: 0,
            status: "running".to_string(),
            message: Some("scan started".to_string()),
        });
    }

    for root in cfg.all_roots() {
        if !root.exists() {
            continue;
        }
        for entry in WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let meta = match std::fs::metadata(path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let mtime = meta
                .modified()
                .ok()
                .map(chrono::DateTime::<Utc>::from)
                .unwrap_or_else(Utc::now);
            let size = meta.len();
            files_seen += 1;

            // incremental: skip if mtime+size unchanged
            let existing: Option<(String, i64)> =
                sqlx::query("SELECT mtime, size FROM media_items WHERE path = ?")
                    .bind(path.to_string_lossy().to_string())
                    .fetch_optional(pool)
                    .await
                    .map_err(|e| Error::Db(e.to_string()))?
                    .map(|r| (r.get::<String, _>("mtime"), r.get::<i64, _>("size")));
            if let Some((em, es)) = existing
                && em == mtime.to_rfc3339()
                && es == size as i64
            {
                continue;
            }

            // determine kind from path heuristics
            let kind = classify(path);
            let title = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let id = MediaItem::stable_id(&path.to_string_lossy());
            let item = MediaItem {
                id,
                kind,
                title: title.clone(),
                year: None,
                path: path.to_path_buf(),
                size,
                mtime,
                content_hash: None,
                metadata_json: None,
            };

            sqlx::query(
                "INSERT INTO media_items (id, kind, title, year, path, size, mtime, content_hash, metadata_json)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT(path) DO UPDATE SET
                   id=excluded.id, kind=excluded.kind, title=excluded.title, year=excluded.year,
                   size=excluded.size, mtime=excluded.mtime, content_hash=excluded.content_hash,
                   metadata_json=excluded.metadata_json, updated_at=datetime('now')",
            )
            .bind(item.id.to_string())
            .bind(format!("{:?}", item.kind))
            .bind(&item.title)
            .bind(item.year)
            .bind(item.path.to_string_lossy().to_string())
            .bind(item.size as i64)
            .bind(item.mtime.to_rfc3339())
            .bind(&item.content_hash)
            .bind(&item.metadata_json)
            .execute(pool)
            .await
            .map_err(|e| Error::Db(e.to_string()))?;
            files_changed += 1;
        }

        if files_seen % 100 == 0
            && let Some(tx) = &progress
        {
            let _ = tx.send(crate::domain::ScanProgress {
                files_seen,
                files_changed,
                status: "running".to_string(),
                message: None,
            });
        }
    }

    if let Some(tx) = &progress {
        let _ = tx.send(crate::domain::ScanProgress {
            files_seen,
            files_changed,
            status: "done".to_string(),
            message: Some("scan finished".to_string()),
        });
    }

    sqlx::query("UPDATE scan_runs SET finished_at=?, files_seen=?, files_changed=?, status='done' WHERE id=?")
        .bind(Utc::now().to_rfc3339())
        .bind(files_seen)
        .bind(files_changed)
        .bind(run_id)
        .execute(pool)
        .await
        .map_err(|e| Error::Db(e.to_string()))?;
    Ok(())
}

fn classify(path: &Path) -> MediaKind {
    let s = path.to_string_lossy().to_lowercase();
    if s.contains("/music/") {
        MediaKind::Music
    } else if s.contains("/anime/") {
        MediaKind::Anime
    } else if s.contains("/tv/") {
        MediaKind::Series
    } else {
        MediaKind::Movie
    }
}
