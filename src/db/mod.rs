use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::config::{Config, Roots};
use crate::domain::Error;
use sqlx::Row;

pub async fn connect(cfg: &Config) -> Result<SqlitePool, Error> {
    let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}", cfg.database.path.display()))
        .map_err(|e| Error::Db(e.to_string()))?
        .create_if_missing(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal);
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(opts)
        .await
        .map_err(|e| Error::Db(e.to_string()))?;
    Ok(pool)
}

pub async fn migrate(cfg: &Config) -> Result<(), Error> {
    let pool = connect(cfg).await?;
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .map_err(|e| Error::Db(e.to_string()))?;
    Ok(())
}

pub async fn reset_catalog(pool: &SqlitePool) -> Result<(), Error> {
    sqlx::query("DELETE FROM media_items")
        .execute(pool)
        .await
        .map_err(|e| Error::Db(e.to_string()))?;
    sqlx::query("DELETE FROM scan_runs")
        .execute(pool)
        .await
        .map_err(|e| Error::Db(e.to_string()))?;
    Ok(())
}

/// Copy the live database into `out_dir` using SQLite `VACUUM INTO`.
///
/// `VACUUM INTO` writes a consistent snapshot even while the database uses WAL.
/// The snapshot file name carries a millisecond timestamp so repeated backups
/// never collide. A `config.toml` in the working directory is copied next to it.
/// Returns the path of the new database file.
pub async fn backup(cfg: &Config, out_dir: &Path) -> Result<PathBuf, Error> {
    std::fs::create_dir_all(out_dir)?;
    let pool = connect(cfg).await?;
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S%3f");
    let destination = out_dir.join(format!("onerarrt-{stamp}.db"));
    let destination_sql = destination.to_string_lossy().into_owned();
    sqlx::query("VACUUM INTO ?")
        .bind(destination_sql)
        .execute(&pool)
        .await
        .map_err(|e| Error::Db(e.to_string()))?;
    pool.close().await;

    let config_file = Path::new("config.toml");
    if config_file.is_file() {
        std::fs::copy(config_file, out_dir.join("config.toml"))?;
    }
    Ok(destination)
}

/// Replace the configured database with the backup at `from`.
///
/// The current database file is copied to `<path>.bak-<timestamp>` before the
/// replacement, so a failed restore still leaves a recoverable file. The WAL
/// sidecars of the old database are removed because they belong to the file
/// being replaced. Migrations run on the restored database afterwards.
/// Returns the path of the safety copy, if the database existed.
pub async fn restore(cfg: &Config, from: &Path) -> Result<Option<PathBuf>, Error> {
    if !from.is_file() {
        return Err(Error::NotFound(format!(
            "backup file not found: {}",
            from.display()
        )));
    }
    if let Some(parent) = cfg
        .database
        .path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }

    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S%3f");
    let safety_copy = if cfg.database.path.is_file() {
        // Flush WAL data into the main file so the safety copy is complete.
        // Best effort: a database opened by another process may refuse it.
        if let Ok(pool) = connect(cfg).await {
            let _ = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
                .execute(&pool)
                .await;
            pool.close().await;
        }
        let mut name = cfg.database.path.as_os_str().to_os_string();
        name.push(format!(".bak-{stamp}"));
        let path = PathBuf::from(name);
        std::fs::copy(&cfg.database.path, &path)?;
        Some(path)
    } else {
        None
    };

    for suffix in ["-wal", "-shm"] {
        let mut name = cfg.database.path.as_os_str().to_os_string();
        name.push(suffix);
        let _ = std::fs::remove_file(PathBuf::from(name));
    }

    std::fs::copy(from, &cfg.database.path)?;
    migrate(cfg).await?;
    Ok(safety_copy)
}

// re-export for convenience
pub use sqlx::SqlitePool;

/// Load library roots persisted in the `library_roots` table.
///
/// Returns only the kinds that have a stored path; callers merge with config defaults.
pub async fn load_library_roots(pool: &SqlitePool) -> Result<Roots, Error> {
    let rows = sqlx::query("SELECT kind, path FROM library_roots")
        .fetch_all(pool)
        .await
        .map_err(|e| Error::Db(e.to_string()))?;
    let mut roots = Roots::default();
    for row in rows {
        let kind: String = row.get("kind");
        let path: String = row.get("path");
        let pb = std::path::PathBuf::from(path);
        match kind.as_str() {
            "movies" => roots.movies = Some(pb),
            "tv" => roots.tv = Some(pb),
            "anime" => roots.anime = Some(pb),
            "music" => roots.music = Some(pb),
            "trash" => roots.trash = Some(pb),
            _ => {}
        }
    }
    Ok(roots)
}

/// Persist a single library root, overwriting any previous value for that kind.
pub async fn save_library_root(pool: &SqlitePool, kind: &str, path: &str) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO library_roots (kind, path, updated_at) VALUES (?, ?, datetime('now'))
         ON CONFLICT(kind) DO UPDATE SET path=excluded.path, updated_at=datetime('now')",
    )
    .bind(kind)
    .bind(path)
    .execute(pool)
    .await
    .map_err(|e| Error::Db(e.to_string()))?;
    Ok(())
}

/// Delete a persisted library root.
pub async fn delete_library_root(pool: &SqlitePool, kind: &str) -> Result<(), Error> {
    sqlx::query("DELETE FROM library_roots WHERE kind = ?")
        .bind(kind)
        .execute(pool)
        .await
        .map_err(|e| Error::Db(e.to_string()))?;
    Ok(())
}

/// Load exclusion patterns persisted in the `exclusions` table.
pub async fn load_exclusions(
    pool: &SqlitePool,
) -> Result<Vec<(i64, String, Option<String>)>, Error> {
    let rows = sqlx::query("SELECT id, pattern, kind FROM exclusions ORDER BY id")
        .fetch_all(pool)
        .await
        .map_err(|e| Error::Db(e.to_string()))?;
    let mut out = Vec::new();
    for row in rows {
        out.push((row.get("id"), row.get("pattern"), row.try_get("kind").ok()));
    }
    Ok(out)
}

/// Delete an API key by id. Returns `NotFound` when it does not exist.
pub async fn delete_api_key(pool: &SqlitePool, id: i64) -> Result<(), Error> {
    let result = sqlx::query("DELETE FROM api_keys WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| Error::Db(e.to_string()))?;
    if result.rows_affected() == 0 {
        return Err(Error::NotFound(format!("api key not found: {id}")));
    }
    Ok(())
}
