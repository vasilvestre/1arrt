//! Polling filesystem watcher.
//!
//! A true inotify watcher is platform specific; this uses the existing
//! incremental scanner on a configurable interval, which is portable and keeps
//! one code path for scan correctness.

use crate::config::Config;
use crate::db::SqlitePool;
use sqlx::Row;

/// Run an incremental scan when the configured interval has elapsed.
pub async fn run_due(pool: &SqlitePool, cfg: &Config) {
    let row = match sqlx::query("SELECT interval_seconds, last_run FROM watch_state WHERE id = 1")
        .fetch_optional(pool)
        .await
    {
        Ok(Some(row)) => row,
        _ => return,
    };
    let interval: i64 = row.get("interval_seconds");
    if interval <= 0 {
        return;
    }
    let last_run: Option<String> = row.try_get("last_run").ok();
    let due = match last_run {
        Some(value) => chrono::DateTime::parse_from_rfc3339(&value)
            .map(|dt| {
                (chrono::Utc::now() - dt.with_timezone(&chrono::Utc)).num_seconds() >= interval
            })
            .unwrap_or(true),
        None => true,
    };
    if !due {
        return;
    }
    let _ = crate::media::scan::run(pool, cfg, false).await;
    let _ = sqlx::query("UPDATE watch_state SET last_run = datetime('now') WHERE id = 1")
        .execute(pool)
        .await;
}
