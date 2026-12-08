//! Extra files for one library entry.
//!
//! A movie that exists as a separate English copy and a separate Latin American
//! Spanish copy is one item with two playable files. The item keeps its own file
//! in `media_items.path`; this module owns the other files, so the rest of the
//! code asks "which files can I play for this item" instead of knowing about
//! versions.

use crate::db::SqlitePool;
use crate::domain::Error;
use chrono::{DateTime, Utc};
use sqlx::Row;
use std::path::{Path, PathBuf};

/// One extra file of an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    pub item_id: String,
    pub path: PathBuf,
    pub size: u64,
    pub mtime: DateTime<Utc>,
}

/// Record an extra file for `item_id`. Re-recording the same path refreshes its
/// size and mtime, so a rescan after a re-encode stays accurate.
pub async fn record(
    pool: &SqlitePool,
    item_id: &str,
    path: &Path,
    size: u64,
    mtime: DateTime<Utc>,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO media_item_copies (path, item_id, size, mtime)
         VALUES (?, ?, ?, ?)
         ON CONFLICT(path) DO UPDATE SET
           item_id=excluded.item_id, size=excluded.size, mtime=excluded.mtime",
    )
    .bind(path.to_string_lossy().to_string())
    .bind(item_id)
    .bind(size as i64)
    .bind(mtime.to_rfc3339())
    .execute(pool)
    .await
    .map_err(|e| Error::Db(e.to_string()))?;
    Ok(())
}

/// The extra files of an item, oldest first.
pub async fn list(pool: &SqlitePool, item_id: &str) -> Result<Vec<Copy>, Error> {
    let rows = sqlx::query(
        "SELECT item_id, path, size, mtime FROM media_item_copies
         WHERE item_id = ? ORDER BY created_at, path",
    )
    .bind(item_id)
    .fetch_all(pool)
    .await
    .map_err(|e| Error::Db(e.to_string()))?;
    Ok(rows
        .into_iter()
        .map(|row| Copy {
            item_id: row.get("item_id"),
            path: PathBuf::from(row.get::<String, _>("path")),
            size: row.get::<i64, _>("size") as u64,
            mtime: row
                .get::<String, _>("mtime")
                .parse()
                .unwrap_or_else(|_| Utc::now()),
        })
        .collect())
}

/// The recorded mtime and size of an extra file, when it is already known.
pub async fn existing(pool: &SqlitePool, path: &str) -> Result<Option<(String, i64)>, Error> {
    let row = sqlx::query("SELECT mtime, size FROM media_item_copies WHERE path = ?")
        .bind(path)
        .fetch_optional(pool)
        .await
        .map_err(|e| Error::Db(e.to_string()))?;
    Ok(row.map(|row| (row.get::<String, _>("mtime"), row.get::<i64, _>("size"))))
}

/// The movie that already owns a file in `folder`, if any. Movies group their
/// files by folder: a second file in the same folder is another copy, not
/// another movie. Series episodes and music tracks stay one item per file.
pub async fn item_in_folder(pool: &SqlitePool, folder: &str) -> Result<Option<String>, Error> {
    let id = sqlx::query_scalar::<_, String>(
        "SELECT id FROM media_items
         WHERE folder = ? AND lower(kind) = 'movie'
         ORDER BY created_at LIMIT 1",
    )
    .bind(folder)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Db(e.to_string()))?;
    Ok(id)
}

/// The movie folder of an item: the parent of its own file.
pub fn folder_of(path: &Path) -> Option<String> {
    path.parent().map(|dir| dir.to_string_lossy().to_string())
}

/// The file to play for a preferred audio language: the first file whose audio
/// tracks satisfy it, else the first file. The fallback keeps playback working
/// when ffprobe cannot read a file or every file is tagged differently.
pub fn choose(files: &[PathBuf], preferred: &str) -> Option<usize> {
    if files.is_empty() {
        return None;
    }
    if preferred.trim().is_empty() {
        return Some(0);
    }
    files
        .iter()
        .position(|path| {
            crate::media::ffprobe::audio_languages(path)
                .is_some_and(|have| crate::domain::languages::language_satisfies(preferred, &have))
        })
        .or(Some(0))
}

#[cfg(test)]
mod tests {
    use super::folder_of;
    use std::path::Path;

    #[test]
    fn a_file_folder_is_its_parent() {
        assert_eq!(
            folder_of(Path::new(
                "/movies/The Matrix (1999)/The Matrix (1999) [a].mkv"
            )),
            Some("/movies/The Matrix (1999)".to_string())
        );
    }
}
