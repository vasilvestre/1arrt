//! Transmission RPC client (JSON over `/transmission/rpc`).

use super::{DownloadClient, QueueState, Torrent};
use crate::domain::Error;
use std::sync::Mutex;

pub struct TransmissionClient {
    rpc_url: String,
    username: Option<String>,
    password: Option<String>,
    session_id: Mutex<Option<String>>,
    client: reqwest::Client,
}

impl TransmissionClient {
    pub fn new(
        base_url: impl Into<String>,
        username: Option<String>,
        password: Option<String>,
    ) -> Self {
        let base = base_url.into();
        let rpc_url = if base.trim_end_matches('/').ends_with("/transmission/rpc") {
            base.trim_end_matches('/').to_string()
        } else {
            format!("{}/transmission/rpc", base.trim_end_matches('/'))
        };
        Self {
            rpc_url,
            username,
            password,
            session_id: Mutex::new(None),
            client: reqwest::Client::new(),
        }
    }

    fn session(&self) -> Option<String> {
        self.session_id
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    fn set_session(&self, value: Option<String>) {
        *self.session_id.lock().unwrap_or_else(|p| p.into_inner()) = value;
    }

    async fn rpc(
        &self,
        method: &str,
        arguments: serde_json::Value,
    ) -> Result<serde_json::Value, Error> {
        for attempt in 0..2 {
            let mut request = self
                .client
                .post(&self.rpc_url)
                .json(&serde_json::json!({"method": method, "arguments": arguments}));
            if let Some(session) = self.session() {
                request = request.header("X-Transmission-Session-Id", session);
            }
            if let Some(user) = &self.username {
                request = request.basic_auth(user, self.password.clone());
            }
            let resp = request
                .send()
                .await
                .map_err(|e| Error::Other(format!("transmission request failed: {e}")))?;
            if resp.status() == reqwest::StatusCode::CONFLICT && attempt == 0 {
                if let Some(id) = resp
                    .headers()
                    .get("X-Transmission-Session-Id")
                    .and_then(|v| v.to_str().ok())
                {
                    self.set_session(Some(id.to_string()));
                }
                continue;
            }
            if !resp.status().is_success() {
                return Err(Error::Other(format!(
                    "transmission returned {}",
                    resp.status()
                )));
            }
            let value: serde_json::Value = resp
                .json()
                .await
                .map_err(|e| Error::Other(format!("transmission JSON error: {e}")))?;
            if value["result"].as_str().unwrap_or("success") != "success" {
                return Err(Error::Other(format!(
                    "transmission error: {}",
                    value["result"]
                )));
            }
            return Ok(value["arguments"].clone());
        }
        Err(Error::Other(
            "transmission session negotiation failed".into(),
        ))
    }
}

#[async_trait::async_trait]
impl DownloadClient for TransmissionClient {
    async fn add(&self, url: &str) -> Result<String, Error> {
        let args = serde_json::json!({"filename": url, "paused": false});
        let value = self.rpc("torrent-add", args).await?;
        let torrent = value
            .get("torrent-added")
            .or_else(|| value.get("torrent-duplicate"));
        Ok(torrent
            .and_then(|t| t["hashString"].as_str())
            .unwrap_or_default()
            .to_string())
    }

    async fn list(&self) -> Result<Vec<Torrent>, Error> {
        let args = serde_json::json!({
            "fields": ["hashString", "name", "percentDone", "status", "eta", "totalSize", "isFinished"]
        });
        let value = self.rpc("torrent-get", args).await?;
        let mut out = Vec::new();
        for item in value["torrents"].as_array().into_iter().flatten() {
            let status = item["status"].as_i64().unwrap_or(0);
            let state = match status {
                0 => QueueState::Paused,
                3 | 4 => QueueState::Downloading,
                6 => QueueState::Seeding,
                _ => QueueState::Unknown,
            };
            out.push(Torrent {
                hash: item["hashString"].as_str().unwrap_or_default().to_string(),
                name: item["name"].as_str().unwrap_or_default().to_string(),
                progress: item["percentDone"].as_f64().unwrap_or(0.0),
                state,
                eta: item["eta"].as_i64().unwrap_or(0),
                size: item["totalSize"].as_u64().unwrap_or(0),
                ..Default::default()
            });
        }
        Ok(out)
    }

    async fn remove(&self, hash: &str, delete_files: bool) -> Result<(), Error> {
        let args = serde_json::json!({"ids": [hash], "delete-local-data": delete_files});
        self.rpc("torrent-remove", args).await?;
        Ok(())
    }
}
