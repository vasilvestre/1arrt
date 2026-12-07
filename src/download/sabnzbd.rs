//! SABnzbd HTTP API client.

use super::{DownloadClient, QueueState, Torrent};
use crate::domain::Error;

pub struct SabnzbdClient {
    base_url: String,
    api_key: String,
    client: reqwest::Client,
}

impl SabnzbdClient {
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.into(),
            client: reqwest::Client::new(),
        }
    }

    async fn request(
        &self,
        mode: &str,
        extra: &[(&str, &str)],
    ) -> Result<serde_json::Value, Error> {
        let mut url = reqwest::Url::parse(&format!("{}/api", self.base_url))
            .map_err(|e| Error::Other(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("mode", mode)
            .append_pair("output", "json")
            .append_pair("apikey", &self.api_key);
        for (key, value) in extra {
            url.query_pairs_mut().append_pair(key, value);
        }
        let resp = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| Error::Other(format!("sabnzbd {mode} failed: {e}")))?;
        let value: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("sabnzbd {mode} JSON: {e}")))?;
        if value.get("status").and_then(|v| v.as_bool()) == Some(false) {
            return Err(Error::Other(format!(
                "sabnzbd error: {}",
                value["error"].as_str().unwrap_or("unknown")
            )));
        }
        Ok(value)
    }
}

fn parse_timeleft(value: &str) -> i64 {
    let mut seconds = 0i64;
    for part in value.split(':') {
        if let Ok(n) = part.parse::<i64>() {
            seconds = seconds * 60 + n;
        }
    }
    seconds
}

#[async_trait::async_trait]
impl DownloadClient for SabnzbdClient {
    async fn add(&self, url: &str) -> Result<String, Error> {
        let value = self.request("addurl", &[("name", url)]).await?;
        Ok(value["nzo_ids"]
            .as_array()
            .and_then(|ids| ids.first())
            .and_then(|id| id.as_str())
            .unwrap_or_default()
            .to_string())
    }

    async fn list(&self) -> Result<Vec<Torrent>, Error> {
        let value = self.request("queue", &[]).await?;
        let mut out = Vec::new();
        for slot in value["queue"]["slots"].as_array().into_iter().flatten() {
            let status = slot["status"].as_str().unwrap_or("");
            let state = match status {
                "Paused" => QueueState::Paused,
                "Completed" => QueueState::Seeding,
                s if s.contains("Failed") => QueueState::Error,
                _ => QueueState::Downloading,
            };
            let mb = slot["mb"].as_f64().unwrap_or(0.0);
            out.push(Torrent {
                hash: slot["nzo_id"].as_str().unwrap_or_default().to_string(),
                name: slot["filename"].as_str().unwrap_or_default().to_string(),
                progress: slot["percentage"].as_f64().unwrap_or(0.0) / 100.0,
                state,
                eta: parse_timeleft(slot["timeleft"].as_str().unwrap_or("0:00:00")),
                size: (mb * 1024.0 * 1024.0) as u64,
                ..Default::default()
            });
        }
        Ok(out)
    }

    async fn remove(&self, hash: &str, delete_files: bool) -> Result<(), Error> {
        self.request(
            "queue",
            &[
                ("name", "delete"),
                ("value", hash),
                ("del_files", if delete_files { "1" } else { "0" }),
            ],
        )
        .await?;
        Ok(())
    }
}
