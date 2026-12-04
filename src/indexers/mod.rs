//! Indexer clients for Torznab, Newznab and Prowlarr.
//!
//! Torznab and Newznab speak the same XML search API. Prowlarr exposes a
//! Torznab-compatible search API under `/api/v1/search`; it authenticates with
//! an `X-Api-Key` header and may answer with JSON or XML.

use std::time::Duration;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde::{Deserialize, Serialize};

use crate::domain::Error;

/// Supported indexer families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum IndexerKind {
    #[default]
    Torznab,
    Newznab,
    Prowlarr,
}

impl<'de> Deserialize<'de> for IndexerKind {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        value.parse().map_err(serde::de::Error::custom)
    }
}

impl IndexerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Torznab => "torznab",
            Self::Newznab => "newznab",
            Self::Prowlarr => "prowlarr",
        }
    }
}

impl std::fmt::Display for IndexerKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for IndexerKind {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "torznab" => Ok(Self::Torznab),
            "newznab" => Ok(Self::Newznab),
            "prowlarr" => Ok(Self::Prowlarr),
            other => Err(Error::Other(format!("unknown indexer kind: {other}"))),
        }
    }
}

/// Stored configuration for one indexer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexerConfig {
    pub name: String,
    pub kind: IndexerKind,
    pub url: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub categories: Vec<i32>,
}

impl IndexerConfig {
    pub fn new(name: impl Into<String>, kind: IndexerKind, url: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind,
            url: url.into(),
            api_key: None,
            categories: Vec::new(),
        }
    }
}

/// One search result from an indexer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub title: String,
    pub download_url: String,
    pub size: u64,
    pub indexer: String,
    pub quality_hint: Option<String>,
    pub magnet: Option<String>,
}

#[async_trait::async_trait]
pub trait Indexer: Send + Sync {
    async fn search(&self, query: &str) -> Result<Vec<Release>, Error>;
    async fn test(&self) -> Result<(), Error>;
}

/// Build the right client for a stored configuration.
pub fn build_indexer(cfg: &IndexerConfig) -> Box<dyn Indexer> {
    match cfg.kind {
        IndexerKind::Torznab | IndexerKind::Newznab => Box::new(TorznabIndexer::new(cfg.clone())),
        IndexerKind::Prowlarr => Box::new(ProwlarrIndexer::new(cfg.clone())),
    }
}

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("onerarrt/0.1")
        .build()
        .unwrap_or_default()
}

fn http_error(err: reqwest::Error) -> Error {
    Error::Other(format!("indexer request failed: {err}"))
}

/// Torznab and Newznab share one XML protocol, so one client serves both.
pub struct TorznabIndexer {
    pub cfg: IndexerConfig,
    pub client: reqwest::Client,
}

/// Newznab returns the same XML document shape as Torznab.
pub type NewznabIndexer = TorznabIndexer;

impl TorznabIndexer {
    pub fn new(cfg: IndexerConfig) -> Self {
        Self {
            cfg,
            client: http_client(),
        }
    }
}

#[async_trait::async_trait]
impl Indexer for TorznabIndexer {
    async fn search(&self, query: &str) -> Result<Vec<Release>, Error> {
        let url = build_torznab_search_url(&self.cfg, query)?;
        let resp = self.client.get(url).send().await.map_err(http_error)?;
        let status = resp.status();
        let body = resp.text().await.map_err(http_error)?;
        if !status.is_success() {
            return Err(Error::Other(format!(
                "indexer {} returned HTTP {status}",
                self.cfg.name
            )));
        }
        parse_torznab_xml(&body, &self.cfg.name)
    }

    async fn test(&self) -> Result<(), Error> {
        let url = build_torznab_caps_url(&self.cfg)?;
        let resp = self.client.get(url).send().await.map_err(http_error)?;
        let status = resp.status();
        if status.is_success() {
            Ok(())
        } else {
            Err(Error::Other(format!(
                "indexer {} caps returned HTTP {status}",
                self.cfg.name
            )))
        }
    }
}

/// Prowlarr API client. Uses `X-Api-Key` and the `/api/v1` search endpoint.
pub struct ProwlarrIndexer {
    pub cfg: IndexerConfig,
    pub client: reqwest::Client,
}

impl ProwlarrIndexer {
    pub fn new(cfg: IndexerConfig) -> Self {
        Self {
            cfg,
            client: http_client(),
        }
    }

    fn request(&self, url: &str) -> reqwest::RequestBuilder {
        let mut req = self.client.get(url);
        if let Some(key) = &self.cfg.api_key {
            req = req.header("X-Api-Key", key);
        }
        req
    }
}

#[async_trait::async_trait]
impl Indexer for ProwlarrIndexer {
    async fn search(&self, query: &str) -> Result<Vec<Release>, Error> {
        let url = build_prowlarr_search_url(&self.cfg, query)?;
        let resp = self.request(&url).send().await.map_err(http_error)?;
        let status = resp.status();
        let body = resp.text().await.map_err(http_error)?;
        if !status.is_success() {
            return Err(Error::Other(format!(
                "prowlarr {} returned HTTP {status}",
                self.cfg.name
            )));
        }
        let body = body.trim_start();
        if body.starts_with('[') || body.starts_with('{') {
            parse_prowlarr_json(body, &self.cfg.name)
        } else {
            parse_torznab_xml(body, &self.cfg.name)
        }
    }

    async fn test(&self) -> Result<(), Error> {
        let url = build_prowlarr_health_url(&self.cfg)?;
        let resp = self.request(&url).send().await.map_err(http_error)?;
        let status = resp.status();
        if status.is_success() {
            Ok(())
        } else {
            Err(Error::Other(format!(
                "prowlarr {} health returned HTTP {status}",
                self.cfg.name
            )))
        }
    }
}

/// Built-in indexer so search works before the user configures anything.
#[derive(Default)]
pub struct LocalTestIndexer {
    pub results: Vec<String>,
}

#[async_trait::async_trait]
impl Indexer for LocalTestIndexer {
    async fn search(&self, query: &str) -> Result<Vec<Release>, Error> {
        Ok(vec![Release {
            title: format!("Sample result for {query}"),
            download_url: "/Videos/sample/stream?static=true".to_string(),
            size: 0,
            indexer: "local-test".to_string(),
            quality_hint: None,
            magnet: None,
        }])
    }

    async fn test(&self) -> Result<(), Error> {
        Ok(())
    }
}

fn trim_base(url: &str) -> &str {
    url.trim_end_matches('/')
}

fn torznab_api_endpoint(base: &str) -> String {
    let base = trim_base(base);
    if base.ends_with("/api") {
        base.to_string()
    } else {
        format!("{base}/api")
    }
}

fn prowlarr_v1_endpoint(base: &str) -> String {
    let base = trim_base(base);
    if let Some(base) = base.strip_suffix("/search") {
        return base.to_string();
    }
    if base.ends_with("/api/v1") {
        base.to_string()
    } else if base.ends_with("/api") {
        format!("{base}/v1")
    } else {
        format!("{base}/api/v1")
    }
}

fn parse_url(url: &str) -> Result<reqwest::Url, Error> {
    reqwest::Url::parse(url).map_err(|e| Error::Other(format!("invalid indexer URL {url}: {e}")))
}

/// Build `{url}/api?t=search&q=...&apikey=...&cat=...`.
pub fn build_torznab_search_url(cfg: &IndexerConfig, query: &str) -> Result<String, Error> {
    let endpoint = torznab_api_endpoint(&cfg.url);
    let mut url = parse_url(&endpoint)?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("t", "search");
        pairs.append_pair("q", query);
        if let Some(key) = cfg.api_key.as_deref().filter(|k| !k.is_empty()) {
            pairs.append_pair("apikey", key);
        }
        if !cfg.categories.is_empty() {
            let cats = cfg
                .categories
                .iter()
                .map(i32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            pairs.append_pair("cat", &cats);
        }
    }
    Ok(url.into())
}

/// Build `{url}/api?t=caps&apikey=...`.
pub fn build_torznab_caps_url(cfg: &IndexerConfig) -> Result<String, Error> {
    let endpoint = torznab_api_endpoint(&cfg.url);
    let mut url = parse_url(&endpoint)?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("t", "caps");
        if let Some(key) = cfg.api_key.as_deref().filter(|k| !k.is_empty()) {
            pairs.append_pair("apikey", key);
        }
    }
    Ok(url.into())
}

pub fn build_prowlarr_search_url(cfg: &IndexerConfig, query: &str) -> Result<String, Error> {
    let endpoint = format!("{}/search", prowlarr_v1_endpoint(&cfg.url));
    let mut url = parse_url(&endpoint)?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("query", query);
        if !cfg.categories.is_empty() {
            let cats = cfg
                .categories
                .iter()
                .map(i32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            pairs.append_pair("categories", &cats);
        }
    }
    Ok(url.into())
}

pub fn build_prowlarr_health_url(cfg: &IndexerConfig) -> Result<String, Error> {
    parse_url(&format!("{}/health", prowlarr_v1_endpoint(&cfg.url))).map(Into::into)
}

/// Parse a Torznab/Newznab XML search response.
///
/// Reads `title`, `link`, `enclosure url/length`, `size`, and the
/// `magneturl`/`magnet` attributes. The namespace prefix is ignored.
pub fn parse_torznab_xml(body: &str, indexer: &str) -> Result<Vec<Release>, Error> {
    let mut reader = Reader::from_str(body);
    reader.config_mut().trim_text(true);

    let mut releases = Vec::new();
    let mut current: Option<ItemState> = None;
    let mut field: Option<Field> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                handle_start(&e, &mut current, &mut field)?;
            }
            Ok(Event::Empty(e)) => {
                handle_start(&e, &mut current, &mut field)?;
            }
            Ok(Event::Text(e)) => {
                if let Some(item) = current.as_mut()
                    && let Some(target) = field
                {
                    let text = e.unescape().map_err(xml_error)?.into_owned();
                    apply_text(item, target, &text);
                }
            }
            Ok(Event::CData(e)) => {
                if let Some(item) = current.as_mut()
                    && let Some(target) = field
                {
                    let text = String::from_utf8_lossy(&e).into_owned();
                    apply_text(item, target, &text);
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"title" | b"link" | b"size" => field = None,
                b"item" => {
                    field = None;
                    if let Some(item) = current.take()
                        && let Some(release) = item.into_release(indexer)
                    {
                        releases.push(release);
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(xml_error(e)),
        }
    }

    Ok(releases)
}

/// Parse the JSON body returned by Prowlarr's `/api/v1/search`.
pub fn parse_prowlarr_json(body: &str, indexer: &str) -> Result<Vec<Release>, Error> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| Error::Other(format!("prowlarr json: {e}")))?;
    let rows = if let Some(rows) = value.as_array() {
        rows
    } else if let Some(rows) = value
        .get("releases")
        .or_else(|| value.get("results"))
        .and_then(|v| v.as_array())
    {
        rows
    } else {
        return Ok(Vec::new());
    };

    let mut releases = Vec::with_capacity(rows.len());
    for row in rows {
        let title = text_field(row, "title").unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let magnet = text_field(row, "magnetUrl")
            .or_else(|| text_field(row, "magnet_url"))
            .or_else(|| text_field(row, "magnet"));
        let download_url = text_field(row, "downloadUrl")
            .or_else(|| text_field(row, "download_url"))
            .or_else(|| magnet.clone())
            .unwrap_or_default();
        if download_url.is_empty() {
            continue;
        }
        let size = row
            .get("size")
            .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
            .unwrap_or(0);
        releases.push(Release {
            quality_hint: quality_hint(&title),
            title,
            download_url,
            size,
            indexer: text_field(row, "indexer").unwrap_or_else(|| indexer.to_string()),
            magnet,
        });
    }
    Ok(releases)
}

fn text_field(row: &serde_json::Value, key: &str) -> Option<String> {
    row.get(key).and_then(|v| v.as_str()).map(str::to_string)
}

#[derive(Debug, Clone, Copy)]
enum Field {
    Title,
    Link,
    Size,
}

#[derive(Debug, Default)]
struct ItemState {
    title: String,
    link: String,
    enclosure_url: Option<String>,
    size: Option<u64>,
    magnet: Option<String>,
}

impl ItemState {
    fn into_release(self, indexer: &str) -> Option<Release> {
        let title = self.title.trim().to_string();
        let link = self.link.trim().to_string();
        let magnet = self.magnet.or_else(|| {
            if link.starts_with("magnet:") {
                Some(link.clone())
            } else {
                None
            }
        });
        let download_url = self
            .enclosure_url
            .filter(|u| !u.is_empty())
            .or_else(|| (!link.is_empty()).then_some(link))
            .or_else(|| magnet.clone())?;
        if title.is_empty() {
            return None;
        }
        Some(Release {
            quality_hint: quality_hint(&title),
            title,
            download_url,
            size: self.size.unwrap_or(0),
            indexer: indexer.to_string(),
            magnet,
        })
    }
}

fn handle_start(
    e: &BytesStart<'_>,
    current: &mut Option<ItemState>,
    field: &mut Option<Field>,
) -> Result<(), Error> {
    match e.local_name().as_ref() {
        b"item" => {
            *current = Some(ItemState::default());
            *field = None;
        }
        b"title" if current.is_some() => *field = Some(Field::Title),
        b"link" if current.is_some() => *field = Some(Field::Link),
        b"size" if current.is_some() => *field = Some(Field::Size),
        b"enclosure" => {
            if let Some(item) = current.as_mut() {
                let mut url = None;
                let mut length = None;
                for attr in e.attributes().with_checks(false) {
                    let attr = attr.map_err(xml_error)?;
                    let key = attr.key.local_name();
                    let value = attr.unescape_value().map_err(xml_error)?.into_owned();
                    match key.as_ref() {
                        b"url" => url = Some(value),
                        b"length" => length = value.parse::<u64>().ok(),
                        _ => {}
                    }
                }
                if let Some(url) = url {
                    item.enclosure_url = Some(url);
                }
                if let Some(length) = length {
                    item.size = Some(length);
                }
            }
        }
        b"attr" => {
            if let Some(item) = current.as_mut() {
                let mut name = None;
                let mut value = None;
                for attr in e.attributes().with_checks(false) {
                    let attr = attr.map_err(xml_error)?;
                    let key = attr.key.local_name();
                    let text = attr.unescape_value().map_err(xml_error)?.into_owned();
                    match key.as_ref() {
                        b"name" => name = Some(text),
                        b"value" => value = Some(text),
                        _ => {}
                    }
                }
                if let (Some(name), Some(value)) = (name, value) {
                    match name.to_ascii_lowercase().as_str() {
                        "size" => {
                            if let Some(size) = parse_size(&value) {
                                item.size = Some(size);
                            }
                        }
                        "magneturl" | "magnet" => item.magnet = Some(value),
                        _ => {}
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn apply_text(item: &mut ItemState, field: Field, text: &str) {
    match field {
        Field::Title => item.title.push_str(text),
        Field::Link => item.link.push_str(text),
        Field::Size => {
            if let Some(size) = parse_size(text) {
                item.size = Some(size);
            }
        }
    }
}

fn parse_size(value: &str) -> Option<u64> {
    let value = value.trim();
    value
        .parse()
        .ok()
        .or_else(|| value.parse::<f64>().ok().map(|v| v as u64))
}

fn xml_error(err: impl std::fmt::Display) -> Error {
    Error::Other(format!("xml parse error: {err}"))
}

/// Best-effort quality label from a release title.
pub fn quality_hint(title: &str) -> Option<String> {
    let title = title.to_ascii_lowercase();
    for (needle, label) in [
        ("2160p", "2160p"),
        ("4k", "2160p"),
        ("uhd", "2160p"),
        ("1080p", "1080p"),
        ("720p", "720p"),
        ("576p", "576p"),
        ("480p", "480p"),
    ] {
        if title.contains(needle) {
            return Some(label.to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const TORZNAB_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed">
  <channel>
    <item>
      <title>The.Matrix.1999.1080p.BluRay.x264</title>
      <link>http://indexer.test/download/1.torrent</link>
      <enclosure url="http://indexer.test/download/1.torrent" length="123456" type="application/x-bittorrent"/>
      <torznab:attr name="size" value="999888"/>
      <torznab:attr name="magneturl" value="magnet:?xt=urn:btih:abc123"/>
    </item>
    <item>
      <title>No.Url.Release.720p</title>
    </item>
  </channel>
</rss>"#;

    fn torznab_cfg(url: &str) -> IndexerConfig {
        IndexerConfig {
            name: "test-torznab".to_string(),
            kind: IndexerKind::Torznab,
            url: url.to_string(),
            api_key: Some("secret".to_string()),
            categories: vec![2000, 5000],
        }
    }

    #[test]
    fn builds_torznab_search_url() {
        let cfg = torznab_cfg("http://localhost:9117/");
        let url = build_torznab_search_url(&cfg, "the matrix").unwrap();
        assert!(url.starts_with("http://localhost:9117/api?"), "{url}");
        assert!(url.contains("t=search"), "{url}");
        assert!(url.contains("q=the+matrix"), "{url}");
        assert!(url.contains("apikey=secret"), "{url}");
        assert!(url.contains("cat=2000%2C5000"), "{url}");
    }

    #[test]
    fn does_not_duplicate_api_suffix() {
        let cfg = torznab_cfg("http://localhost:9117/1/api");
        let url = build_torznab_search_url(&cfg, "x").unwrap();
        assert!(url.starts_with("http://localhost:9117/1/api?"), "{url}");
        assert!(!url.contains("/api/api"), "{url}");
    }

    #[test]
    fn builds_prowlarr_urls() {
        let cfg = IndexerConfig {
            name: "prowlarr".to_string(),
            kind: IndexerKind::Prowlarr,
            url: "http://localhost:9696".to_string(),
            api_key: Some("key".to_string()),
            categories: Vec::new(),
        };
        let search = build_prowlarr_search_url(&cfg, "matrix").unwrap();
        assert_eq!(search, "http://localhost:9696/api/v1/search?query=matrix");
        assert_eq!(
            build_prowlarr_health_url(&cfg).unwrap(),
            "http://localhost:9696/api/v1/health"
        );
    }

    #[test]
    fn parses_torznab_xml() {
        let releases = parse_torznab_xml(TORZNAB_XML, "test-torznab").unwrap();
        assert_eq!(releases.len(), 1, "item without URL is skipped");
        let release = &releases[0];
        assert_eq!(release.title, "The.Matrix.1999.1080p.BluRay.x264");
        assert_eq!(
            release.download_url,
            "http://indexer.test/download/1.torrent"
        );
        assert_eq!(release.size, 999_888);
        assert_eq!(release.indexer, "test-torznab");
        assert_eq!(release.quality_hint.as_deref(), Some("1080p"));
        assert_eq!(
            release.magnet.as_deref(),
            Some("magnet:?xt=urn:btih:abc123")
        );
    }

    #[test]
    fn parses_prowlarr_json() {
        let body = r#"[
            {"title":"Show.S01E01.2160p","size":42,"downloadUrl":"http://p/1","magnetUrl":"magnet:?xt=1","indexer":"X"}
        ]"#;
        let releases = parse_prowlarr_json(body, "prowlarr").unwrap();
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].title, "Show.S01E01.2160p");
        assert_eq!(releases[0].download_url, "http://p/1");
        assert_eq!(releases[0].size, 42);
        assert_eq!(releases[0].indexer, "X");
        assert_eq!(releases[0].quality_hint.as_deref(), Some("2160p"));
    }

    #[tokio::test]
    async fn torznab_search_reads_wiremock() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api"))
            .and(query_param("t", "search"))
            .and(query_param("q", "matrix"))
            .and(query_param("apikey", "secret"))
            .respond_with(ResponseTemplate::new(200).set_body_string(TORZNAB_XML))
            .mount(&server)
            .await;

        let cfg = torznab_cfg(&server.uri());
        let releases = TorznabIndexer::new(cfg).search("matrix").await.unwrap();
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].title, "The.Matrix.1999.1080p.BluRay.x264");
    }

    #[tokio::test]
    async fn torznab_test_calls_caps() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api"))
            .and(query_param("t", "caps"))
            .respond_with(ResponseTemplate::new(200).set_body_string("<caps/>"))
            .mount(&server)
            .await;

        let cfg = torznab_cfg(&server.uri());
        TorznabIndexer::new(cfg).test().await.unwrap();
    }

    #[tokio::test]
    async fn local_indexer_returns_sample() {
        let releases = LocalTestIndexer::default()
            .search("anything")
            .await
            .unwrap();
        assert_eq!(releases.len(), 1);
        assert_eq!(
            releases[0].download_url,
            "/Videos/sample/stream?static=true"
        );
    }
}

pub mod rss;
