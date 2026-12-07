//! Deluge WebUI JSON-RPC client.
//!
//! Deluge exposes `/json` with `auth.login` and `web.*`/`core.*` methods. The
//! session cookie from login is captured and sent on the following call.

use super::{DownloadClient, QueueState, Torrent};
use crate::domain::Error;
use std::sync::Mutex;

pub struct DelugeClient {
    url: String,
    password: String,
    client: reqwest::Client,
    cookie: Mutex<Option<String>>,
}

impl DelugeClient {
    pub fn new(base_url: impl Into<String>, password: impl Into<String>) -> Self {
        let base = base_url.into();
        let url = format!("{}/json", base.trim_end_matches('/'));
        Self {
            url,
            password: password.into(),
            client: reqwest::Client::new(),
            cookie: Mutex::new(None),
        }
    }

    fn set_cookie(&self, value: Option<String>) {
        *self.cookie.lock().unwrap_or_else(|p| p.into_inner()) = value;
    }

    fn cookie(&self) -> Option<String> {
        self.cookie
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    async fn login(&self) -> Result<(), Error> {
        let resp = self
            .client
            .post(&self.url)
            .json(&serde_json::json!({
                "method": "auth.login",
                "params": [self.password],
                "id": 1
            }))
            .send()
            .await
            .map_err(|e| Error::Other(format!("deluge login failed: {e}")))?;
        let cookie = resp
            .headers()
            .get(reqwest::header::SET_COOKIE)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.split(';').next().unwrap_or_default().to_string());
        self.set_cookie(cookie);
        let value: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("deluge login JSON: {e}")))?;
        if value["result"].as_bool() != Some(true) {
            return Err(Error::Other("deluge login rejected".into()));
        }
        Ok(())
    }

    async fn call(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, Error> {
        self.login().await?;
        let mut request = self.client.post(&self.url).json(&serde_json::json!({
            "method": method,
            "params": params,
            "id": 2
        }));
        if let Some(cookie) = self.cookie() {
            request = request.header(reqwest::header::COOKIE, cookie);
        }
        let resp = request
            .send()
            .await
            .map_err(|e| Error::Other(format!("deluge {method} failed: {e}")))?;
        let value: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("deluge {method} JSON: {e}")))?;
        if let Some(error) = value.get("error")
            && !error.is_null()
        {
            return Err(Error::Other(format!("deluge error: {error}")));
        }
        Ok(value["result"].clone())
    }
}

#[async_trait::async_trait]
impl DownloadClient for DelugeClient {
    async fn add(&self, url: &str) -> Result<String, Error> {
        let result = self
            .call("web.add_torrents", serde_json::json!([[{ "path": url }]]))
            .await?;
        // Deluge returns [true] or the new torrent hash depending on version.
        Ok(result
            .as_array()
            .and_then(|a| a.first())
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string())
    }

    async fn list(&self) -> Result<Vec<Torrent>, Error> {
        let result = self
            .call(
                "web.update_ui",
                serde_json::json!([
                    ["name", "progress", "state", "eta", "total_size", "hash"],
                    {}
                ]),
            )
            .await?;
        let mut out = Vec::new();
        if let Some(torrents) = result["torrents"].as_object() {
            for (hash, item) in torrents {
                let state = match item["state"].as_str().unwrap_or("") {
                    s if s.contains("Downloading") => QueueState::Downloading,
                    s if s.contains("Seeding") => QueueState::Seeding,
                    s if s.contains("Paused") => QueueState::Paused,
                    s if s.contains("Error") => QueueState::Error,
                    _ => QueueState::Unknown,
                };
                out.push(Torrent {
                    hash: item["hash"].as_str().unwrap_or(hash).to_string(),
                    name: item["name"].as_str().unwrap_or_default().to_string(),
                    progress: item["progress"].as_f64().unwrap_or(0.0) / 100.0,
                    state,
                    eta: item["eta"].as_i64().unwrap_or(0),
                    size: item["total_size"].as_u64().unwrap_or(0),
                    ..Default::default()
                });
            }
        }
        Ok(out)
    }

    async fn remove(&self, hash: &str, delete_files: bool) -> Result<(), Error> {
        self.call(
            "core.remove_torrent",
            serde_json::json!([hash, delete_files]),
        )
        .await?;
        Ok(())
    }
}
