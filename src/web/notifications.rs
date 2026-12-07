//! Outbound webhook notifications.

use serde_json::Value;
use sqlx::Row;

/// Dispatch an event to all registered webhooks that subscribe to it.
/// Best-effort: failures are logged and never propagated.
///
/// A target with a `plugin` set (see `docs/interop.md` §4.4 and
/// `/api/v1/plugins`) sends that plugin's formatted one-line string as
/// `{"text": ...}` instead of the default `{"event", "name", "payload"}`
/// body; a target with none keeps today's behavior unchanged.
pub async fn dispatch(
    pool: &sqlx::SqlitePool,
    event: &str,
    payload: Value,
    #[cfg(feature = "plugins")] plugins: &crate::plugins::PluginHost,
) {
    #[cfg(feature = "plugins")]
    let select = "SELECT name, url, events, plugin FROM notifications";
    #[cfg(not(feature = "plugins"))]
    let select = "SELECT name, url, events FROM notifications";
    let rows = match sqlx::query(select).fetch_all(pool).await {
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
        #[cfg(feature = "plugins")]
        let body = {
            let plugin: Option<String> = row.get("plugin");
            match plugin.as_deref().and_then(|p| {
                let event_json =
                    serde_json::json!({"event": event, "name": name, "payload": payload})
                        .to_string();
                plugins.format(p, &event_json)
            }) {
                Some(Ok(text)) => serde_json::json!({"text": text}),
                Some(Err(e)) => {
                    tracing::warn!(webhook = %name, plugin = ?plugin, error = %e, "plugin formatting failed; falling back to default body");
                    serde_json::json!({"event": event, "name": name, "payload": payload})
                }
                None => serde_json::json!({"event": event, "name": name, "payload": payload}),
            }
        };
        #[cfg(not(feature = "plugins"))]
        let body = serde_json::json!({"event": event, "name": name, "payload": payload});
        let _ = client
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|e| tracing::warn!(webhook = %name, url = %url, error = %e, "notification dispatch failed"));
    }
}
