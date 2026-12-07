//! TheTVDB v4 search provider.

use crate::domain::Error;
use crate::media::metadata::{ExternalIds, SearchCandidate};
use std::sync::Mutex;

pub struct TvdbProvider {
    base_url: String,
    api_key: String,
    token: Mutex<Option<String>>,
    client: reqwest::Client,
}

impl TvdbProvider {
    pub fn from_env() -> Option<Self> {
        let api_key = std::env::var("ONERARRT_TVDB_API_KEY").ok()?;
        if api_key.trim().is_empty() {
            return None;
        }
        let base_url = std::env::var("ONERARRT_TVDB_BASE_URL")
            .unwrap_or_else(|_| "https://api4.thetvdb.com".to_string())
            .trim_end_matches('/')
            .to_string();
        Some(Self {
            base_url,
            api_key,
            token: Mutex::new(None),
            client: reqwest::Client::new(),
        })
    }

    async fn token(&self) -> Result<String, Error> {
        if let Ok(guard) = self.token.lock()
            && let Some(token) = guard.clone()
        {
            return Ok(token);
        }
        let resp = self
            .client
            .post(format!("{}/v4/login", self.base_url))
            .json(&serde_json::json!({ "apikey": self.api_key }))
            .send()
            .await
            .map_err(|e| Error::Other(format!("tvdb login failed: {e}")))?;
        let value: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("tvdb login JSON: {e}")))?;
        let token = value["data"]["token"]
            .as_str()
            .ok_or_else(|| Error::Other("tvdb login returned no token".to_string()))?
            .to_string();
        if let Ok(mut guard) = self.token.lock() {
            *guard = Some(token.clone());
        }
        Ok(token)
    }

    pub async fn search(&self, query: &str) -> Result<Vec<SearchCandidate>, Error> {
        let token = self.token().await?;
        let mut url = reqwest::Url::parse(&format!("{}/v4/search", self.base_url))
            .map_err(|e| Error::Other(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("query", query)
            .append_pair("type", "series");
        let resp = self
            .client
            .get(url)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| Error::Other(format!("tvdb search failed: {e}")))?;
        let value: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("tvdb search JSON: {e}")))?;
        let mut out = Vec::new();
        for item in value["data"].as_array().into_iter().flatten() {
            let Some(title) = item["name"].as_str() else {
                continue;
            };
            out.push(SearchCandidate {
                ids: ExternalIds {
                    tmdb: None,
                    imdb: None,
                    tvdb: item["tvdb_id"].as_i64(),
                },
                title: title.to_string(),
                original_title: None,
                year: item["year"].as_str().and_then(|y| y.parse().ok()),
                overview: item["overview"].as_str().map(str::to_string),
                poster: None,
                backdrop: None,
                vote_average: None,
            });
        }
        Ok(out)
    }
}
