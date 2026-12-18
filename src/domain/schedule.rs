//! Interval checks on the `last_run` text columns.
//!
//! The database writes those stamps with SQLite `datetime('now')`, which is UTC
//! in the form `2026-12-18 00:33:09`. Some rows and callers carry RFC 3339
//! instead, so both shapes parse here.

use chrono::{DateTime, NaiveDateTime, Utc};

/// Read a `last_run` stamp written by SQLite or as RFC 3339.
///
/// Returns `None` for an unreadable stamp, which callers treat as due, so one
/// bad row cannot stall a task forever.
pub fn last_run_at(stamp: &str) -> Option<DateTime<Utc>> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(stamp) {
        return Some(dt.with_timezone(&Utc));
    }
    NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S%.f"))
        .map(|naive| naive.and_utc())
        .ok()
}

/// True when `interval_seconds` have elapsed since `last_run`, or when the task
/// never ran.
pub fn due(last_run: Option<&str>, interval_seconds: i64, now: DateTime<Utc>) -> bool {
    match last_run.and_then(last_run_at) {
        Some(last) => (now - last).num_seconds() >= interval_seconds,
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(stamp: &str) -> DateTime<Utc> {
        last_run_at(stamp).unwrap()
    }

    #[test]
    fn sqlite_stamp_is_not_due_right_after_a_run() {
        let now = at("2026-12-18 00:34:09");
        assert!(!due(Some("2026-12-18 00:33:09"), 3600, now));
    }

    #[test]
    fn sqlite_stamp_is_due_when_the_interval_elapsed() {
        let now = at("2026-12-18 01:33:09");
        assert!(due(Some("2026-12-18 00:33:09"), 3600, now));
    }

    #[test]
    fn rfc3339_stamp_parses_to_the_same_instant() {
        assert_eq!(at("2026-12-18T00:33:09Z"), at("2026-12-18 00:33:09"));
        assert!(!due(
            Some("2026-12-18T00:33:09Z"),
            3600,
            at("2026-12-18 00:34:09")
        ));
    }

    #[test]
    fn missing_or_unreadable_stamp_is_due() {
        let now = at("2026-12-18 00:33:09");
        assert!(due(None, 3600, now));
        assert!(due(Some("not a timestamp"), 3600, now));
    }
}
