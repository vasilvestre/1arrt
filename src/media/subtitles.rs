//! OpenSubtitles provider.
//!
//! Uses the OpenSubtitles REST API with an API key from
//! `ONERARRT_OPENSUBTITLES_API_KEY`. The provider is optional: without a key
//! `client()` returns `None` and the API reports the feature as unavailable.

use crate::domain::Error;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleHit {
    pub file_id: i64,
    pub language: String,
    pub title: String,
    pub release: Option<String>,
    pub downloads: i64,
}

pub struct OpenSubtitles {
    api_key: String,
    base_url: String,
    client: reqwest::Client,
}

/// Build a provider from the environment. Returns `None` without a key.
pub fn client() -> Option<OpenSubtitles> {
    let api_key = std::env::var("ONERARRT_OPENSUBTITLES_API_KEY").ok()?;
    let api_key = api_key.trim().to_string();
    if api_key.is_empty() {
        return None;
    }
    let base_url = std::env::var("ONERARRT_OPENSUBTITLES_BASE_URL")
        .unwrap_or_else(|_| "https://api.opensubtitles.com".to_string())
        .trim_end_matches('/')
        .to_string();
    Some(OpenSubtitles {
        api_key,
        base_url,
        client: reqwest::Client::new(),
    })
}

impl OpenSubtitles {
    pub async fn search(&self, query: &str, lang: &str) -> Result<Vec<SubtitleHit>, Error> {
        let mut url = reqwest::Url::parse(&format!("{}/api/v1/subtitles", self.base_url))
            .map_err(|e| Error::Other(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("query", query)
            .append_pair("languages", lang);
        let resp = self
            .client
            .get(url)
            .header("Api-Key", &self.api_key)
            .header("User-Agent", "onerarrt/0.1.0")
            .send()
            .await
            .map_err(|e| Error::Other(format!("opensubtitles search failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(Error::Other(format!(
                "opensubtitles returned {}",
                resp.status()
            )));
        }
        let value: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("opensubtitles JSON error: {e}")))?;
        let mut hits = Vec::new();
        for item in value["data"].as_array().into_iter().flatten() {
            let attrs = &item["attributes"];
            let language = attrs["language"].as_str().unwrap_or(lang).to_string();
            let title = attrs["feature_details"]["title"]
                .as_str()
                .or_else(|| attrs["release"].as_str())
                .unwrap_or("")
                .to_string();
            let release = attrs["release"].as_str().map(str::to_string);
            let downloads = attrs["download_count"].as_i64().unwrap_or(0);
            if let Some(files) = attrs["files"].as_array() {
                for file in files {
                    if let Some(file_id) = file["file_id"].as_i64() {
                        hits.push(SubtitleHit {
                            file_id,
                            language: language.clone(),
                            title: title.clone(),
                            release: release.clone(),
                            downloads,
                        });
                    }
                }
            }
        }
        hits.truncate(25);
        Ok(hits)
    }

    pub async fn download(&self, file_id: i64) -> Result<Vec<u8>, Error> {
        let resp = self
            .client
            .post(format!("{}/api/v1/download", self.base_url))
            .header("Api-Key", &self.api_key)
            .header("User-Agent", "onerarrt/0.1.0")
            .json(&serde_json::json!({ "file_id": file_id }))
            .send()
            .await
            .map_err(|e| Error::Other(format!("opensubtitles download failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(Error::Other(format!(
                "opensubtitles download returned {}",
                resp.status()
            )));
        }
        let value: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("opensubtitles JSON error: {e}")))?;
        let link = value["link"]
            .as_str()
            .ok_or_else(|| Error::Other("opensubtitles response has no link".to_string()))?;
        let file = self
            .client
            .get(link)
            .send()
            .await
            .map_err(|e| Error::Other(format!("opensubtitles file fetch failed: {e}")))?;
        let bytes = file
            .bytes()
            .await
            .map_err(|e| Error::Other(format!("opensubtitles body error: {e}")))?;
        Ok(bytes.to_vec())
    }
}
