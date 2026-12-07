//! NZBGet JSON-RPC client.

use super::{DownloadClient, QueueState, Torrent};
use crate::domain::Error;

pub struct NzbgetClient {
    url: String,
    username: String,
    password: String,
    client: reqwest::Client,
}

impl NzbgetClient {
    pub fn new(
        base_url: impl Into<String>,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        Self {
            url: format!("{}/jsonrpc", base_url.into().trim_end_matches('/')),
            username: username.into(),
            password: password.into(),
            client: reqwest::Client::new(),
        }
    }

    async fn call(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, Error> {
        let resp = self
            .client
            .post(&self.url)
            .basic_auth(&self.username, Some(&self.password))
            .json(&serde_json::json!({"method": method, "params": params}))
            .send()
            .await
            .map_err(|e| Error::Other(format!("nzbget {method} failed: {e}")))?;
        let value: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("nzbget {method} JSON: {e}")))?;
        if let Some(error) = value.get("error").and_then(|v| v.as_str())
            && !error.is_empty()
        {
            return Err(Error::Other(format!("nzbget error: {error}")));
        }
        Ok(value["result"].clone())
    }
}

#[async_trait::async_trait]
impl DownloadClient for NzbgetClient {
    async fn add(&self, url: &str) -> Result<String, Error> {
        let result = self
            .call(
                "appendurl",
                serde_json::json!([url, "", 0, false, false, "", 0, "SCORE", []]),
            )
            .await?;
        Ok(result
            .as_i64()
            .map(|id| id.to_string())
            .or_else(|| result.as_str().map(str::to_string))
            .unwrap_or_default())
    }

    async fn list(&self) -> Result<Vec<Torrent>, Error> {
        let result = self.call("listgroups", serde_json::json!([])).await?;
        let mut out = Vec::new();
        for item in result.as_array().into_iter().flatten() {
            let status = item["Status"].as_str().unwrap_or("");
            let state = match status {
                s if s.contains("PAUSED") => QueueState::Paused,
                s if s.contains("ERROR") || s.contains("FAILURE") => QueueState::Error,
                _ => QueueState::Downloading,
            };
            let remaining = item["RemainingSizeMB"].as_f64().unwrap_or(0.0);
            let total = item["FileSizeMB"].as_f64().unwrap_or(0.0);
            let progress = if total > 0.0 {
                (total - remaining) / total
            } else {
                0.0
            };
            out.push(Torrent {
                hash: item["NZBID"]
                    .as_i64()
                    .map(|id| id.to_string())
                    .unwrap_or_default(),
                name: item["NZBName"].as_str().unwrap_or_default().to_string(),
                progress,
                state,
                eta: 0,
                size: (total * 1024.0 * 1024.0) as u64,
                ..Default::default()
            });
        }
        Ok(out)
    }

    async fn remove(&self, hash: &str, _delete_files: bool) -> Result<(), Error> {
        let id: i64 = hash
            .parse()
            .map_err(|_| Error::Other(format!("invalid nzbget id: {hash}")))?;
        self.call("editqueue", serde_json::json!(["GroupDelete", "", [id]]))
            .await?;
        Ok(())
    }
}
