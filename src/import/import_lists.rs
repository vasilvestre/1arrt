//! Import-list parsing.
//!
//! A list is either JSON (`[{"title":"...","year":2020,"kind":"movie"}]` or a
//! plain array of titles) or RSS/Atom with `<item><title>...`. Sync creates
//! pending requests from the parsed entries; duplicate titles are skipped.

use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportEntry {
    pub title: String,
    pub year: Option<i32>,
    pub kind: String,
}

#[derive(Debug, Deserialize)]
struct JsonEntry {
    title: String,
    #[serde(default)]
    year: Option<i32>,
    #[serde(default)]
    kind: Option<String>,
}

/// Parse a JSON list: either an array of objects or an array of strings.
pub fn parse_json(body: &str) -> Vec<ImportEntry> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        if let Some(title) = item.as_str() {
            let title = title.trim();
            if !title.is_empty() {
                out.push(ImportEntry {
                    title: title.to_string(),
                    year: None,
                    kind: "movie".to_string(),
                });
            }
        } else if let Ok(entry) = serde_json::from_value::<JsonEntry>(item.clone()) {
            let title = entry.title.trim().to_string();
            if !title.is_empty() {
                out.push(ImportEntry {
                    title,
                    year: entry.year,
                    kind: entry
                        .kind
                        .unwrap_or_else(|| "movie".to_string())
                        .to_ascii_lowercase(),
                });
            }
        }
    }
    out
}

/// Parse RSS/Atom item titles. Returns one movie entry per title.
pub fn parse_rss(body: &str) -> Vec<ImportEntry> {
    use quick_xml::Reader;
    use quick_xml::events::Event;

    let mut reader = Reader::from_str(body);
    reader.config_mut().trim_text(true);
    let mut out = Vec::new();
    let mut in_item = false;
    let mut in_title = false;
    let mut title = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(tag)) => {
                let name = tag.name().as_ref().to_vec();
                if name == b"item" || name == b"entry" {
                    in_item = true;
                } else if in_item && name == b"title" {
                    in_title = true;
                    title.clear();
                }
            }
            Ok(Event::Text(text)) => {
                if in_title {
                    title.push_str(&text.unescape().unwrap_or_default());
                }
            }
            Ok(Event::End(tag)) => {
                let name = tag.name().as_ref().to_vec();
                if name == b"item" || name == b"entry" {
                    in_item = false;
                    let clean = title.trim().to_string();
                    if !clean.is_empty() {
                        out.push(ImportEntry {
                            title: clean,
                            year: None,
                            kind: "movie".to_string(),
                        });
                    }
                    title.clear();
                } else if name == b"title" {
                    in_title = false;
                }
            }
            Err(_) => break,
            _ => {}
        }
    }
    out
}

/// Pick a parser from the body shape.
pub fn parse(body: &str) -> Vec<ImportEntry> {
    let trimmed = body.trim_start();
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        parse_json(body)
    } else {
        parse_rss(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_json_objects_and_strings() {
        let body = r#"[{"title":"Dune","year":2021,"kind":"movie"},"Alien"]"#;
        let entries = parse_json(body);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].title, "Dune");
        assert_eq!(entries[0].year, Some(2021));
        assert_eq!(entries[1].title, "Alien");
    }

    #[test]
    fn parses_rss_titles() {
        let body = r#"<rss><channel>
            <item><title>Dune</title></item>
            <item><title>  Alien  </title></item>
        </channel></rss>"#;
        let entries = parse_rss(body);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].title, "Dune");
        assert_eq!(entries[1].title, "Alien");
    }

    #[test]
    fn picks_parser_by_shape() {
        assert_eq!(parse("[\"A\"]").len(), 1);
        assert_eq!(parse("<rss><item><title>B</title></item></rss>").len(), 1);
        assert!(parse("not a list").is_empty());
    }
}

/// Parse a TMDB list response: `{"items":[{"title":..,"release_date":..}]}`.
pub fn parse_tmdb(body: &str) -> Vec<ImportEntry> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let Some(items) = value["items"].as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(title) = item["title"].as_str().or_else(|| item["name"].as_str()) else {
            continue;
        };
        let title = title.trim();
        if title.is_empty() {
            continue;
        }
        let year = item["release_date"]
            .as_str()
            .or_else(|| item["first_air_date"].as_str())
            .and_then(|date| date.get(0..4))
            .and_then(|year| year.parse::<i32>().ok());
        let kind = item["media_type"].as_str().unwrap_or("movie");
        out.push(ImportEntry {
            title: title.to_string(),
            year,
            kind: if kind == "tv" { "series" } else { "movie" }.to_string(),
        });
    }
    out
}

/// Parse a Trakt watchlist response: `[{"movie":{"title":..,"year":..}}]`.
pub fn parse_trakt(body: &str) -> Vec<ImportEntry> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let (media, kind) = if let Some(movie) = item.get("movie") {
            (movie, "movie")
        } else if let Some(show) = item.get("show") {
            (show, "series")
        } else {
            continue;
        };
        let Some(title) = media["title"].as_str() else {
            continue;
        };
        let title = title.trim();
        if title.is_empty() {
            continue;
        }
        out.push(ImportEntry {
            title: title.to_string(),
            year: media["year"].as_i64().map(|y| y as i32),
            kind: kind.to_string(),
        });
    }
    out
}

#[cfg(test)]
mod provider_tests {
    use super::*;

    #[test]
    fn parses_tmdb_list() {
        let body = r#"{"items":[{"title":"Dune","release_date":"2021-10-22","media_type":"movie"},{"name":"Dark","first_air_date":"2017-12-01","media_type":"tv"}]}"#;
        let entries = parse_tmdb(body);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].year, Some(2021));
        assert_eq!(entries[1].kind, "series");
    }

    #[test]
    fn parses_trakt_watchlist() {
        let body = r#"[{"movie":{"title":"Alien","year":1979}},{"show":{"title":"Severance","year":2022}}]"#;
        let entries = parse_trakt(body);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].title, "Alien");
        assert_eq!(entries[1].kind, "series");
    }
}
