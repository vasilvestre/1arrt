//! Torznab RSS sync.
//!
//! `fetch` builds a Torznab query URL, downloads the feed and returns
//! [`Release`] values. `parse_rss_xml` is pure and testable without a network.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::domain::Error;
use crate::indexers::{Release, quality_hint};

/// Torznab search endpoint selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchKind {
    Search,
    TvSearch,
    MovieSearch,
    MusicSearch,
}

impl SearchKind {
    fn as_str(self) -> &'static str {
        match self {
            SearchKind::Search => "search",
            SearchKind::TvSearch => "tvsearch",
            SearchKind::MovieSearch => "moviesearch",
            SearchKind::MusicSearch => "musicsearch",
        }
    }
}

/// Parameters for one RSS/Torznab query.
#[derive(Debug, Clone, Default)]
pub struct RssQuery {
    pub kind: Option<SearchKind>,
    pub query: Option<String>,
    pub categories: Vec<i32>,
    pub api_key: Option<String>,
    pub limit: Option<u32>,
}

impl RssQuery {
    /// `?t=search&q=...`
    pub fn search(query: impl Into<String>) -> Self {
        Self {
            kind: Some(SearchKind::Search),
            query: Some(query.into()),
            ..Self::default()
        }
    }

    /// `?t=tvsearch&cat=...`
    pub fn tv(categories: impl IntoIterator<Item = i32>) -> Self {
        Self {
            kind: Some(SearchKind::TvSearch),
            categories: categories.into_iter().collect(),
            ..Self::default()
        }
    }

    pub fn with_api_key(mut self, key: impl Into<String>) -> Self {
        self.api_key = Some(key.into());
        self
    }

    pub fn with_limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }
}

/// Build the Torznab URL. Existing query parameters are preserved.
pub fn build_url(base: &str, query: &RssQuery) -> Result<String, Error> {
    let base = base.trim();
    let endpoint = if base.contains('?') || base.trim_end_matches('/').ends_with("/api") {
        base.trim_end_matches('/').to_string()
    } else {
        format!("{}/api", base.trim_end_matches('/'))
    };
    let mut url = reqwest::Url::parse(&endpoint)
        .map_err(|e| Error::Other(format!("invalid rss url {base}: {e}")))?;

    let existing: Vec<String> = url.query_pairs().map(|(key, _)| key.into_owned()).collect();
    let mut pairs = url.query_pairs_mut();
    if !existing.iter().any(|key| key == "t") {
        pairs.append_pair("t", query.kind.unwrap_or(SearchKind::Search).as_str());
    }
    if let Some(text) = query.query.as_deref().filter(|text| !text.is_empty())
        && !existing.iter().any(|key| key == "q")
    {
        pairs.append_pair("q", text);
    }
    if !query.categories.is_empty() && !existing.iter().any(|key| key == "cat") {
        let categories = query
            .categories
            .iter()
            .map(i32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        pairs.append_pair("cat", &categories);
    }
    if let Some(key) = query.api_key.as_deref().filter(|key| !key.is_empty())
        && !existing.iter().any(|item| item == "apikey")
    {
        pairs.append_pair("apikey", key);
    }
    if let Some(limit) = query.limit
        && !existing.iter().any(|key| key == "limit")
    {
        pairs.append_pair("limit", &limit.to_string());
    }
    drop(pairs);
    Ok(url.into())
}

/// Fetch a Torznab RSS feed and parse its items.
pub async fn fetch(
    client: &reqwest::Client,
    url: &str,
    query: &RssQuery,
) -> Result<Vec<Release>, Error> {
    let target = build_url(url, query)?;
    let label = url_label(&target);
    let response = client.get(&target).send().await.map_err(net_error)?;
    let status = response.status();
    if !status.is_success() {
        return Err(Error::Other(format!("rss {label} returned HTTP {status}")));
    }
    let body = response.text().await.map_err(net_error)?;
    parse_rss_xml(&body, &label)
}

/// A short, secret-free label for error messages: scheme, host and path.
fn url_label(url: &str) -> String {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return "rss".to_string();
    };
    match parsed.host_str() {
        Some(host) => format!("{}://{host}{}", parsed.scheme(), parsed.path()),
        None => parsed.path().to_string(),
    }
}

fn net_error(err: reqwest::Error) -> Error {
    Error::Other(format!("rss request failed: {err}"))
}

/// Parse a Torznab/Newznab RSS document.
pub fn parse_rss_xml(body: &str, indexer: &str) -> Result<Vec<Release>, Error> {
    let mut reader = Reader::from_str(body);
    reader.config_mut().trim_text(true);

    let mut releases = Vec::new();
    let mut current: Option<ItemState> = None;
    let mut field: Option<Field> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) => {
                handle_element(&element, &mut current, &mut field, true)?;
            }
            Ok(Event::Empty(element)) => {
                handle_element(&element, &mut current, &mut field, false)?;
            }
            Ok(Event::Text(text)) => {
                if let Some(item) = current.as_mut()
                    && let Some(target) = field
                {
                    let value = text.unescape().map_err(xml_error)?.into_owned();
                    apply_text(item, target, &value);
                }
            }
            Ok(Event::CData(data)) => {
                if let Some(item) = current.as_mut()
                    && let Some(target) = field
                {
                    let value = String::from_utf8_lossy(&data).into_owned();
                    apply_text(item, target, &value);
                }
            }
            Ok(Event::End(end)) => match end.local_name().as_ref() {
                b"title" | b"link" | b"guid" | b"size" => field = None,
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
            Err(err) => return Err(xml_error(err)),
        }
    }

    Ok(releases)
}

#[derive(Debug, Clone, Copy)]
enum Field {
    Title,
    Link,
    Guid,
    Size,
}

#[derive(Debug, Default)]
struct ItemState {
    title: String,
    link: String,
    guid: String,
    enclosure_url: Option<String>,
    size: Option<u64>,
    magnet: Option<String>,
}

impl ItemState {
    fn into_release(self, indexer: &str) -> Option<Release> {
        let title = self.title.trim().to_string();
        if title.is_empty() {
            return None;
        }
        let link = self.link.trim().to_string();
        let guid = self.guid.trim().to_string();
        let magnet = self.magnet.or_else(|| {
            if link.starts_with("magnet:") {
                Some(link.clone())
            } else if guid.starts_with("magnet:") {
                Some(guid.clone())
            } else {
                None
            }
        });
        let download_url = self
            .enclosure_url
            .filter(|value| !value.is_empty())
            .or_else(|| (!link.is_empty()).then_some(link))
            .or_else(|| {
                (guid.starts_with("http://") || guid.starts_with("https://")).then_some(guid)
            })
            .or_else(|| magnet.clone())?;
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

fn handle_element(
    element: &BytesStart<'_>,
    current: &mut Option<ItemState>,
    field: &mut Option<Field>,
    allow_text_field: bool,
) -> Result<(), Error> {
    match element.local_name().as_ref() {
        b"item" => {
            *current = Some(ItemState::default());
            *field = None;
        }
        b"title" if allow_text_field && current.is_some() => *field = Some(Field::Title),
        b"link" if allow_text_field && current.is_some() => *field = Some(Field::Link),
        b"guid" if allow_text_field && current.is_some() => *field = Some(Field::Guid),
        b"size" if allow_text_field && current.is_some() => *field = Some(Field::Size),
        b"enclosure" => {
            if let Some(item) = current.as_mut()
                && let Some(url) = attribute(element, b"url")?
                && !url.is_empty()
            {
                item.enclosure_url = Some(url);
            }
            if let Some(item) = current.as_mut()
                && let Some(length) = attribute(element, b"length")?
                && let Some(size) = parse_size(&length)
            {
                item.size = Some(size);
            }
        }
        b"attr" => {
            if let Some(item) = current.as_mut()
                && let (Some(name), Some(value)) =
                    (attribute(element, b"name")?, attribute(element, b"value")?)
            {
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
        _ => {}
    }
    Ok(())
}

fn attribute(element: &BytesStart<'_>, key: &[u8]) -> Result<Option<String>, Error> {
    let mut value = None;
    for attr in element.attributes().with_checks(false) {
        let attr = attr.map_err(xml_error)?;
        if attr.key.local_name().as_ref() == key {
            value = Some(attr.unescape_value().map_err(xml_error)?.into_owned());
        }
    }
    Ok(value)
}

fn apply_text(item: &mut ItemState, field: Field, text: &str) {
    match field {
        Field::Title => item.title.push_str(text),
        Field::Link => item.link.push_str(text),
        Field::Guid => item.guid.push_str(text),
        Field::Size => {
            if let Some(size) = parse_size(text) {
                item.size = Some(size);
            }
        }
    }
}

fn parse_size(value: &str) -> Option<u64> {
    value
        .trim()
        .parse()
        .ok()
        .or_else(|| value.trim().parse::<f64>().ok().map(|bytes| bytes as u64))
}

fn xml_error(err: impl std::fmt::Display) -> Error {
    Error::Other(format!("rss xml parse error: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed">
  <channel>
    <title>Feed</title>
    <item>
      <title>Show.S01E01.1080p.WEB-DL.x264-GROUP</title>
      <link>http://indexer.test/download/1</link>
      <enclosure url="http://indexer.test/download/1.torrent" length="1500000000" type="application/x-bittorrent"/>
      <torznab:attr name="size" value="1500000000"/>
    </item>
    <item>
      <title>Show.S01E02.2160p.WEB-DL.x265-GROUP</title>
      <guid>magnet:?xt=urn:btih:abc123</guid>
    </item>
    <item>
      <title>No.Url.Release.720p</title>
    </item>
  </channel>
</rss>"#;

    #[test]
    fn builds_tvsearch_url() {
        let query = RssQuery::tv([5000, 5030]);
        let url = build_url("http://indexer.test", &query).unwrap();
        assert!(url.starts_with("http://indexer.test/api?"), "{url}");
        assert!(url.contains("t=tvsearch"), "{url}");
        assert!(url.contains("cat=5000%2C5030"), "{url}");
    }

    #[test]
    fn builds_search_url_with_api_key() {
        let query = RssQuery::search("the matrix").with_api_key("secret");
        let url = build_url("http://indexer.test/api", &query).unwrap();
        assert!(url.contains("t=search"), "{url}");
        assert!(url.contains("q=the+matrix"), "{url}");
        assert!(url.contains("apikey=secret"), "{url}");
    }

    #[test]
    fn keeps_existing_t_parameter() {
        let query = RssQuery::default();
        let url = build_url("http://indexer.test/api?t=tvsearch&cat=5000", &query).unwrap();
        assert!(url.contains("t=tvsearch"), "{url}");
        assert!(!url.contains("t=search"), "{url}");
        assert!(url.contains("cat=5000"), "{url}");
    }

    #[test]
    fn parses_rss_items() {
        let releases = parse_rss_xml(FEED, "indexer.test").unwrap();
        assert_eq!(releases.len(), 2, "item without URL is skipped");
        assert_eq!(releases[0].title, "Show.S01E01.1080p.WEB-DL.x264-GROUP");
        assert_eq!(
            releases[0].download_url,
            "http://indexer.test/download/1.torrent"
        );
        assert_eq!(releases[0].size, 1_500_000_000);
        assert_eq!(releases[0].quality_hint.as_deref(), Some("1080p"));
        assert_eq!(releases[1].title, "Show.S01E02.2160p.WEB-DL.x265-GROUP");
        assert_eq!(releases[1].download_url, "magnet:?xt=urn:btih:abc123");
        assert_eq!(
            releases[1].magnet.as_deref(),
            Some("magnet:?xt=urn:btih:abc123")
        );
    }

    #[tokio::test]
    async fn fetch_reads_wiremock() {
        use wiremock::matchers::{method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api"))
            .and(query_param("t", "tvsearch"))
            .and(query_param("cat", "5000"))
            .respond_with(ResponseTemplate::new(200).set_body_string(FEED))
            .mount(&server)
            .await;

        let client = reqwest::Client::new();
        let releases = fetch(&client, &server.uri(), &RssQuery::tv([5000]))
            .await
            .unwrap();
        assert_eq!(releases.len(), 2);
        assert_eq!(
            releases[0].indexer,
            url_label(&format!("{}/api", server.uri()))
        );
    }
}
