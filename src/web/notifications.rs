//! Outbound webhook notifications.

use serde_json::Value;
use sqlx::Row;

/// Dispatch an event to all registered webhooks that subscribe to it.
/// Best-effort: failures are logged and never propagated.
pub async fn dispatch(pool: &sqlx::SqlitePool, event: &str, payload: Value) {
    let rows = match sqlx::query("SELECT name, url, events FROM notifications")
        .fetch_all(pool)
        .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(error = %e, "failed to load notifications");
            return;
        }
    };
    for row in rows {
        let name: String = row.get("name");
        let url: String = row.get("url");
        let events_raw: String = row.get("events");
        let events: Vec<String> = serde_json::from_str(&events_raw).unwrap_or_default();
        if !events.is_empty() && !events.iter().any(|e| e == event || e == "*") {
            continue;
        }
        let client = reqwest::Client::new();
        let body = serde_json::json!({"event": event, "name": name, "payload": payload});
        let _ = client
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|e| tracing::warn!(webhook = %name, url = %url, error = %e, "notification dispatch failed"));
    }
}
