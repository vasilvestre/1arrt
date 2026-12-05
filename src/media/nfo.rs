//! Minimal NFO reader for genres and people.

/// Genres and actor names found in an NFO document.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NfoMetadata {
    pub genres: Vec<String>,
    pub people: Vec<String>,
}

/// Parse `<genre>` and `<name>` text from a movie/tvshow NFO.
pub fn parse(xml: &str) -> NfoMetadata {
    use quick_xml::Reader;
    use quick_xml::events::Event;

    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut out = NfoMetadata::default();
    let mut current: Option<String> = None;
    let mut text = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) => {
                let name = tag.name().as_ref().to_vec();
                if name == b"genre" || name == b"name" {
                    current = Some(String::from_utf8_lossy(&name).to_string());
                    text.clear();
                }
            }
            Ok(Event::Text(value)) => {
                if current.is_some() {
                    text.push_str(&value.unescape().unwrap_or_default());
                }
            }
            Ok(Event::End(tag)) => {
                let name = tag.name().as_ref().to_vec();
                if (name == b"genre" || name == b"name")
                    && let Some(field) = current.take()
                {
                    let value = text.trim().to_string();
                    if !value.is_empty() {
                        if field == "genre" {
                            out.genres.push(value);
                        } else {
                            out.people.push(value);
                        }
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    out.genres.sort();
    out.genres.dedup();
    out.people.sort();
    out.people.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn parses_genres_and_names() {
        let xml = r#"<movie><genre>Action</genre><genre>Sci-Fi</genre><actor><name>Keanu</name></actor></movie>"#;
        let meta = parse(xml);
        assert_eq!(meta.genres, vec!["Action", "Sci-Fi"]);
        assert_eq!(meta.people, vec!["Keanu"]);
    }
}
