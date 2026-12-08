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

    let exclusions: Vec<String> = crate::db::load_exclusions(pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|entry| entry.1)
        .collect();

    for (kind, root) in cfg.all_roots() {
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
            let path_str = path.to_string_lossy();
            if exclusions
                .iter()
                .any(|pat| !pat.is_empty() && path_str.contains(pat))
            {
                continue;
            }

            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt" | "sub") {
                let _ = sqlx::query("INSERT OR IGNORE INTO subtitles (path, format) VALUES (?, ?)")
                    .bind(path_str.to_string())
                    .bind(ext.clone())
                    .execute(pool)
                    .await;
                continue;
            }
            if matches!(
                ext.as_str(),
                "nfo" | "jpg" | "jpeg" | "png" | "webp" | "sfv" | "txt"
            ) {
                continue;
            }
            // Only index finished media: a download client's own in-progress files
            // (qBittorrent's hashed ".parts", ".!qb", partial ".torrent" sidecars) have
            // no video or audio extension, so they fall out of this allowlist.
            if !matches!(
                ext.as_str(),
                "mkv"
                    | "mp4"
                    | "avi"
                    | "mov"
                    | "m4v"
                    | "ts"
                    | "wmv"
                    | "flv"
                    | "webm"
                    | "mpg"
                    | "mpeg"
                    | "mp3"
                    | "flac"
                    | "m4a"
                    | "ogg"
                    | "wav"
                    | "aac"
                    | "wma"
                    | "opus"
            ) {
                continue;
            }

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
            let path_string = path.to_string_lossy().to_string();

            if kind == MediaKind::Movie
                && let Some(folder) = crate::media::copies::folder_of(path)
            {
                let _ = sqlx::query(
                    "UPDATE media_items SET folder = ? WHERE path = ? AND folder IS NULL",
                )
                .bind(folder)
                .bind(&path_string)
                .execute(pool)
                .await;
            }

            if matches!(kind, MediaKind::Movie | MediaKind::Music)
                && let Some(title) = sqlx::query("SELECT title FROM media_items WHERE path = ?")
                    .bind(&path_string)
                    .fetch_optional(pool)
                    .await
                    .map_err(|e| Error::Db(e.to_string()))?
                    .map(|r| r.get::<String, _>("title"))
            {
                let guess = crate::media::matching::guess_display_title(&title);
                let _ = sqlx::query(
                    "UPDATE media_items SET display_title = ? WHERE path = ? AND display_title IS NULL",
                )
                .bind(guess)
                .bind(&path_string)
                .execute(pool)
                .await;
            }

            // incremental: skip if mtime+size unchanged
            let existing: Option<(String, i64)> =
                sqlx::query("SELECT mtime, size FROM media_items WHERE path = ?")
                    .bind(&path_string)
                    .fetch_optional(pool)
                    .await
                    .map_err(|e| Error::Db(e.to_string()))?
                    .map(|r| (r.get::<String, _>("mtime"), r.get::<i64, _>("size")))
                    .or(crate::media::copies::existing(pool, &path_string).await?);
            if let Some((em, es)) = existing
                && em == mtime.to_rfc3339()
                && es == size as i64
            {
                continue;
            }

            index_file(pool, path, size, mtime, kind).await?;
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

/// Record one media file: its library item, its episode row for series, and the
/// genres and people of a neighbouring NFO. The scan and the importer share it.
pub async fn index_file(
    pool: &SqlitePool,
    path: &Path,
    size: u64,
    mtime: chrono::DateTime<Utc>,
    kind: MediaKind,
) -> Result<(), Error> {
    let title = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let id = MediaItem::stable_id(&path.to_string_lossy());
    let folder = (kind == MediaKind::Movie)
        .then(|| crate::media::copies::folder_of(path))
        .flatten();
    // A second movie file in a folder that already holds a movie is another
    // copy of it, not a second movie: Jellyfin would offer both as sources.
    if let Some(folder) = &folder
        && let Some(existing) = crate::media::copies::item_in_folder(pool, folder).await?
        && sqlx::query_scalar::<_, String>("SELECT path FROM media_items WHERE id = ?")
            .bind(&existing)
            .fetch_optional(pool)
            .await
            .ok()
            .flatten()
            .is_some_and(|own| own != path.to_string_lossy())
    {
        return crate::media::copies::record(pool, &existing, path, size, mtime).await;
    }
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
    // A readable guess, replaced by a provider's own title once `tmdb_match` finds one.
    // Series and anime keep the raw title here: their shown name comes from the series
    // folder, not this column, and the episode marker this would strip is still useful.
    let display_title = matches!(item.kind, MediaKind::Movie | MediaKind::Music)
        .then(|| crate::media::matching::guess_display_title(&item.title));

    sqlx::query(
        "INSERT INTO media_items (id, kind, title, display_title, year, path, size, mtime, content_hash, metadata_json, folder)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(path) DO UPDATE SET
           id=excluded.id, kind=excluded.kind, title=excluded.title, year=excluded.year,
           size=excluded.size, mtime=excluded.mtime, content_hash=excluded.content_hash,
           metadata_json=COALESCE(excluded.metadata_json, media_items.metadata_json),
           display_title=COALESCE(media_items.display_title, excluded.display_title),
           folder=COALESCE(media_items.folder, excluded.folder), updated_at=datetime('now')",
    )
    .bind(item.id.to_string())
    .bind(format!("{:?}", item.kind))
    .bind(&item.title)
    .bind(&display_title)
    .bind(item.year)
    .bind(item.path.to_string_lossy().to_string())
    .bind(item.size as i64)
    .bind(item.mtime.to_rfc3339())
    .bind(&item.content_hash)
    .bind(&item.metadata_json)
    .bind(&folder)
    .execute(pool)
    .await
    .map_err(|e| Error::Db(e.to_string()))?;

    if matches!(item.kind, MediaKind::Series | MediaKind::Anime)
        && let Some((season, episode)) = parse_episode_number(&item.title)
    {
        let parent = path.parent().unwrap_or(path);
        let series_id = MediaItem::stable_id(&parent.to_string_lossy()).to_string();
        let episode_id = MediaItem::stable_id(&format!("{}:{}", series_id, item.title));
        let _ = sqlx::query(
            "INSERT INTO episodes (id, series_id, season, episode, title, path)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               series_id=excluded.series_id, season=excluded.season,
               episode=excluded.episode, title=excluded.title",
        )
        .bind(episode_id.to_string())
        .bind(series_id)
        .bind(season)
        .bind(episode)
        .bind(&item.title)
        .bind(item.path.to_string_lossy().to_string())
        .execute(pool)
        .await;
    }
    let nfo_name = if matches!(item.kind, MediaKind::Series | MediaKind::Anime) {
        "tvshow.nfo"
    } else {
        "movie.nfo"
    };
    let nfo_path = path.parent().unwrap_or(path).join(nfo_name);
    if let Ok(xml) = std::fs::read_to_string(&nfo_path) {
        let meta = crate::media::nfo::parse(&xml);
        for genre in &meta.genres {
            let _ = sqlx::query("INSERT OR IGNORE INTO genres (name) VALUES (?)")
                .bind(genre)
                .execute(pool)
                .await;
            if let Ok(Some(id)) =
                sqlx::query_scalar::<_, i64>("SELECT id FROM genres WHERE name = ?")
                    .bind(genre)
                    .fetch_optional(pool)
                    .await
            {
                let _ = sqlx::query(
                    "INSERT OR IGNORE INTO item_genres (item_id, genre_id) VALUES (?, ?)",
                )
                .bind(item.id.to_string())
                .bind(id)
                .execute(pool)
                .await;
            }
        }
        for person in &meta.people {
            let _ = sqlx::query("INSERT OR IGNORE INTO persons (name) VALUES (?)")
                .bind(person)
                .execute(pool)
                .await;
            if let Ok(Some(id)) =
                sqlx::query_scalar::<_, i64>("SELECT id FROM persons WHERE name = ?")
                    .bind(person)
                    .fetch_optional(pool)
                    .await
            {
                let _ = sqlx::query(
                    "INSERT OR IGNORE INTO item_persons (item_id, person_id, role) VALUES (?, ?, 'actor')",
                )
                .bind(item.id.to_string())
                .bind(id)
                .execute(pool)
                .await;
            }
        }
    }
    Ok(())
}

/// Parse `S01E02` (case-insensitive) from a filename stem.
pub(crate) fn parse_episode_number(name: &str) -> Option<(i32, i32)> {
    use std::sync::OnceLock;
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"(?i)s(\d{1,3})[ ._-]?e(\d{1,4})").unwrap());
    let caps = re.captures(name)?;
    let season = caps.get(1)?.as_str().parse().ok()?;
    let episode = caps.get(2)?.as_str().parse().ok()?;
    Some((season, episode))
}

#[cfg(test)]
mod episode_tests {
    use super::parse_episode_number;

    #[test]
    fn parses_common_episode_patterns() {
        assert_eq!(parse_episode_number("Show.S01E02.1080p"), Some((1, 2)));
        assert_eq!(parse_episode_number("Show - s3e10"), Some((3, 10)));
        assert_eq!(parse_episode_number("Show.S01E02E03"), Some((1, 2)));
        assert_eq!(parse_episode_number("Random Movie"), None);
    }
}
