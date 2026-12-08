//! From a grabbed release to a library file.
//!
//! Every release sent to a download client gets a row in `grabs`, and `tick`
//! moves each row forward from what the client reports:
//!
//! ```text
//! grabbed ──> downloading ──> imported
//!    │             │
//!    └─────────────┴──> failed  (missing from the client, client error, stalled,
//!                                nothing importable): release blocklisted
//! ```
//!
//! A grab whose info hash is unknown (an NZB, an unreachable .torrent) is
//! `untracked` and never moves. Each transition is published as an [`Event`];
//! what reacts to it (re-search, notifications, the UI) subscribes in `api`, so
//! this module knows nothing about requests or HTTP.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use sqlx::{Row, SqlitePool};
use tokio::sync::broadcast;

use crate::domain::{Error, MediaKind};
use crate::download::{DownloadClient, QueueState, infohash};
use crate::importer::{ImportReport, ImportStatus};

/// A grab the client stopped making progress on for this long fails.
// ponytail: fixed; a setting when someone needs slower trackers.
pub const STALL_AFTER: Duration = Duration::hours(6);
/// A grab the client still does not list after this long fails: the add was lost.
pub const MISSING_AFTER: Duration = Duration::minutes(15);

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Grabbed {
        grab: i64,
        title: String,
    },
    Imported {
        grab: i64,
        title: String,
        files: Vec<PathBuf>,
        request_id: Option<i64>,
    },
    Failed {
        grab: i64,
        title: String,
        reason: String,
        request_id: Option<i64>,
    },
}

pub type Events = broadcast::Sender<Event>;

pub fn events() -> Events {
    broadcast::channel(64).0
}

/// A release about to be sent to a download client.
pub struct Release<'a> {
    pub url: &'a str,
    pub title: &'a str,
    pub request_id: Option<i64>,
    pub item_id: Option<&'a str>,
}

/// Where finished downloads are and where imports go.
pub struct Library {
    pub completed: PathBuf,
    pub movies: PathBuf,
    pub tv: PathBuf,
}

/// Send a release to the client and start tracking it. Returns the grab id and
/// the info hash when one is known. `required_audio` is remembered on the grab
/// so the import can check the downloaded file's real tracks.
pub async fn grab(
    pool: &SqlitePool,
    events: &Events,
    client: &dyn DownloadClient,
    release: Release<'_>,
    required_audio: &[String],
    now: DateTime<Utc>,
) -> Result<(i64, Option<String>), Error> {
    let returned = client.add(release.url).await?;
    let hash = match returned.is_empty() {
        false => Some(returned.to_ascii_lowercase()),
        true => infohash::resolve(release.url).await,
    };
    let state = if hash.is_some() {
        "grabbed"
    } else {
        "untracked"
    };
    let now = now.to_rfc3339();
    let id = sqlx::query(
        "INSERT INTO grabs (title, hash, state, progress_at, request_id, item_id, required_audio, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(release.title)
    .bind(&hash)
    .bind(state)
    .bind(&now)
    .bind(release.request_id)
    .bind(release.item_id)
    .bind(required_audio.join(","))
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .map_err(|e| Error::Db(e.to_string()))?
    .last_insert_rowid();
    let _ = events.send(Event::Grabbed {
        grab: id,
        title: release.title.to_string(),
    });
    Ok((id, hash))
}

/// Move every open grab one step, from the client's current torrent list.
pub async fn tick(
    pool: &SqlitePool,
    events: &Events,
    client: &dyn DownloadClient,
    library: Option<&Library>,
    now: DateTime<Utc>,
) -> Result<(), Error> {
    let torrents: HashMap<String, crate::download::Torrent> = client
        .list()
        .await?
        .into_iter()
        .map(|t| (t.hash.to_ascii_lowercase(), t))
        .collect();
    let rows = sqlx::query(
        "SELECT id, title, hash, progress, progress_at, created_at, request_id, required_audio
         FROM grabs WHERE state IN ('grabbed', 'downloading')",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Db(e.to_string()))?;
    for row in rows {
        let required_audio: Vec<String> = row
            .get::<String, _>("required_audio")
            .split(',')
            .filter(|code| !code.is_empty())
            .map(str::to_string)
            .collect();
        let grab = Grab {
            id: row.get("id"),
            title: row.get("title"),
            hash: row.get("hash"),
            request_id: row.get("request_id"),
            required_audio,
        };
        let since = |column: &str| {
            DateTime::parse_from_rfc3339(&row.get::<String, _>(column))
                .map(|t| now - t.with_timezone(&Utc))
                .unwrap_or_default()
        };
        let outcome = match torrents.get(&grab.hash) {
            None if since("created_at") > MISSING_AFTER => {
                Some(Err(("the download client does not have it", false)))
            }
            None => None,
            Some(t) if t.state == QueueState::Error => {
                Some(Err(("the download client reports an error", true)))
            }
            Some(t) if t.progress >= 1.0 => match library {
                Some(library) => Some(Ok(
                    import(pool, library, &t.name, &grab.required_audio).await
                )),
                None => None, // nowhere to import yet: try again next tick
            },
            Some(t) if t.progress > row.get::<f64, _>("progress") => {
                set(pool, grab.id, "downloading", Some((t.progress, now)), None).await?;
                None
            }
            Some(_) if since("progress_at") > STALL_AFTER => {
                Some(Err(("stalled: no progress for 6 hours", true)))
            }
            Some(_) => None,
        };
        match outcome {
            None => {}
            Some(Ok(Ok(files))) => {
                set(pool, grab.id, "imported", None, None).await?;
                let _ = events.send(Event::Imported {
                    grab: grab.id,
                    title: grab.title,
                    files,
                    request_id: grab.request_id,
                });
            }
            Some(Ok(Err(reason))) => fail(pool, events, client, &grab, &reason, false).await?,
            Some(Err((reason, remove))) => {
                fail(pool, events, client, &grab, reason, remove).await?
            }
        }
    }
    Ok(())
}

struct Grab {
    id: i64,
    title: String,
    hash: String,
    request_id: Option<i64>,
    required_audio: Vec<String>,
}

async fn set(
    pool: &SqlitePool,
    id: i64,
    state: &str,
    progress: Option<(f64, DateTime<Utc>)>,
    error: Option<&str>,
) -> Result<(), Error> {
    let now = Utc::now().to_rfc3339();
    let (progress, progress_at) = match progress {
        Some((value, at)) => (Some(value), Some(at.to_rfc3339())),
        None => (None, None),
    };
    sqlx::query(
        "UPDATE grabs SET state = ?, progress = COALESCE(?, progress),
           progress_at = COALESCE(?, progress_at), error = ?, updated_at = ? WHERE id = ?",
    )
    .bind(state)
    .bind(progress)
    .bind(progress_at)
    .bind(error)
    .bind(now)
    .bind(id)
    .execute(pool)
    .await
    .map_err(|e| Error::Db(e.to_string()))?;
    Ok(())
}

/// Mark the grab failed, blocklist its release so a re-search skips it, and drop
/// it from the client when it is broken there.
async fn fail(
    pool: &SqlitePool,
    events: &Events,
    client: &dyn DownloadClient,
    grab: &Grab,
    reason: &str,
    remove: bool,
) -> Result<(), Error> {
    set(pool, grab.id, "failed", None, Some(reason)).await?;
    let _ = sqlx::query("INSERT OR IGNORE INTO blacklist (title, reason) VALUES (?, ?)")
        .bind(&grab.title)
        .bind(reason)
        .execute(pool)
        .await;
    if remove && let Err(e) = client.remove(&grab.hash, true).await {
        tracing::warn!(grab = grab.id, error = %e, "failed grab not removed from the client");
    }
    tracing::warn!(grab = grab.id, title = %grab.title, reason, "grab failed");
    let _ = events.send(Event::Failed {
        grab: grab.id,
        title: grab.title.clone(),
        reason: reason.to_string(),
        request_id: grab.request_id,
    });
    Ok(())
}

/// Import one finished download (a file or a folder) into the library.
async fn import(
    pool: &SqlitePool,
    library: &Library,
    name: &str,
    required_audio: &[String],
) -> Result<Vec<PathBuf>, String> {
    let reports = import_completed(pool, library, Some(name), required_audio).await;
    if reports.is_empty() {
        return Err(format!("no video file in the download '{name}'"));
    }
    let mut files = Vec::new();
    for report in reports {
        match (report.status, report.destination) {
            (ImportStatus::Imported | ImportStatus::Duplicate, Some(dest)) => files.push(dest),
            _ => {
                return Err(report
                    .reason
                    .unwrap_or_else(|| format!("import of {} failed", report.source.display())));
            }
        }
    }
    Ok(files)
}

/// Import the video files under the completed-downloads folder, or only those of
/// the top-level entry `only`, and index each imported file in the library.
/// `required_audio` is checked against each file's real tracks: a file missing
/// one of them is refused, so the grab fails and a re-search runs.
pub async fn import_completed(
    pool: &SqlitePool,
    library: &Library,
    only: Option<&str>,
    required_audio: &[String],
) -> Vec<ImportReport> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&library.completed)
        .into_iter()
        .flatten()
        .flatten()
    {
        if only.is_some_and(|only| entry.file_name().to_string_lossy() != only) {
            continue;
        }
        collect_videos(&entry.path(), &mut files);
    }
    let mut reports = Vec::new();
    for path in files {
        let file_name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (kind, meta) = crate::importer::release_metadata(&file_name);
        let root = match kind {
            MediaKind::Series => &library.tv,
            _ => &library.movies,
        };
        let mode = crate::import::Mode::HardlinkPreferred;
        if let Some(reason) = missing_audio(&path, required_audio) {
            let report = ImportReport::refused(&path, mode, reason);
            if let Err(error) = report.record(pool).await {
                tracing::warn!(source = %report.source.display(), %error, "failed to record import history");
            }
            reports.push(report);
            continue;
        }
        let _ = std::fs::create_dir_all(root);
        let request = crate::importer::ImportRequest {
            source: &path,
            root,
            kind,
            metadata: &meta,
            mode,
            trash_root: None,
            trash_on_failure: false,
            dry_run: false,
        };
        let report = crate::importer::import_and_record(pool, &request).await;
        if report.status == ImportStatus::Imported
            && let Some(dest) = &report.destination
            && let Ok(file) = std::fs::metadata(dest)
        {
            let mtime = file
                .modified()
                .map(DateTime::<Utc>::from)
                .unwrap_or_else(|_| Utc::now());
            if let Err(e) =
                crate::media::scan::index_file(pool, dest, file.len(), mtime, kind).await
            {
                tracing::warn!(path = %dest.display(), error = %e, "imported file not indexed");
            }
            tracing::info!(source = %path.display(), destination = %dest.display(), "imported");
        }
        reports.push(report);
    }
    reports
}

/// Why a file cannot enter the library for `required_audio`, when ffprobe can
/// tell. `None` when the file is fine or ffprobe is unavailable: the check is
/// best effort, and the release name already went through the profile.
fn missing_audio(path: &Path, required: &[String]) -> Option<String> {
    if required.is_empty() {
        return None;
    }
    let have = crate::media::ffprobe::audio_languages(path)?;
    let missing = crate::domain::quality::missing_languages(required, &have);
    if missing.is_empty() {
        return None;
    }
    let have = match have.is_empty() {
        true => "none tagged".to_string(),
        false => have.join(", "),
    };
    Some(format!(
        "missing required audio: {} (file has: {have})",
        missing.join(", ")
    ))
}

/// Video files at `path`, or anywhere under it when it is a folder (season packs).
fn collect_videos(path: &Path, out: &mut Vec<PathBuf>) {
    const VIDEO: [&str; 6] = ["mkv", "mp4", "m4v", "avi", "ts", "webm"];
    if path.is_dir() {
        for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
            collect_videos(&entry.path(), out);
        }
    } else if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| VIDEO.contains(&e.to_ascii_lowercase().as_str()))
        && !path
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains("sample")
    {
        out.push(path.to_path_buf());
    }
}

/// The most recent grabs, newest first, for the API and debugging.
pub async fn recent(pool: &SqlitePool, limit: i64) -> Result<Vec<serde_json::Value>, Error> {
    let rows = sqlx::query(
        "SELECT id, title, hash, state, progress, error, request_id, required_audio, created_at, updated_at
         FROM grabs ORDER BY id DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Db(e.to_string()))?;
    Ok(rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "id": r.get::<i64, _>("id"),
                "title": r.get::<String, _>("title"),
                "hash": r.get::<Option<String>, _>("hash"),
                "state": r.get::<String, _>("state"),
                "progress": r.get::<f64, _>("progress"),
                "error": r.get::<Option<String>, _>("error"),
                "request_id": r.get::<Option<i64>, _>("request_id"),
                "required_audio": r.get::<String, _>("required_audio"),
                "created_at": r.get::<String, _>("created_at"),
                "updated_at": r.get::<String, _>("updated_at"),
            })
        })
        .collect())
}
