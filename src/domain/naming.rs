//! Naming templates, variable rendering and path-component sanitizing.
//!
//! The engine is intentionally dependency free and deterministic: the same
//! metadata and template always render the same path.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum NamingError {
    #[error("reserved windows name: {0}")]
    Reserved(String),
    #[error("invalid component")]
    Invalid,
}

/// Windows device names that cannot be used as a file or folder name.
fn is_reserved(base: &str) -> bool {
    let upper = base.to_uppercase();
    let stem = upper.split('.').next().unwrap_or("");
    matches!(stem, "CON" | "PRN" | "AUX" | "NUL")
        || (stem.starts_with("COM")
            && stem.len() == 4
            && stem[3..].chars().all(|c| ('1'..='9').contains(&c)))
        || (stem.starts_with("LPT")
            && stem.len() == 4
            && stem[3..].chars().all(|c| ('1'..='9').contains(&c)))
}

/// Sanitize a single path component.
///
/// Removes characters Windows and POSIX disagree on, strips trailing spaces
/// and dots, truncates to 255 bytes without splitting a UTF-8 code point and
/// rejects Windows reserved device names.
pub fn sanitize(s: &str) -> Result<String, NamingError> {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if "<>:\"/\\|?*".contains(c) || c.is_control() {
            continue;
        }
        out.push(c);
    }
    trim_trailing(&mut out);
    truncate_bytes(&mut out, 255);
    trim_trailing(&mut out);
    if out.is_empty() {
        out = "_".to_string();
    }
    if is_reserved(&out) {
        return Err(NamingError::Reserved(out));
    }
    Ok(out)
}

/// Sanitize a component, prefixing a reserved name with `_` instead of failing.
pub fn sanitize_relaxed(s: &str) -> String {
    match sanitize(s) {
        Ok(value) => value,
        Err(NamingError::Reserved(value)) => {
            let prefixed = format!("_{value}");
            sanitize(&prefixed).unwrap_or(prefixed)
        }
        Err(_) => "_".to_string(),
    }
}

fn trim_trailing(out: &mut String) {
    while out.ends_with(' ') || out.ends_with('.') {
        out.pop();
    }
}

fn truncate_bytes(out: &mut String, max: usize) {
    while out.len() > max {
        out.pop();
    }
}

/// Render a template with variables.
///
/// Supports `{key}` and `{key:00}` (zero padding to the width of the spec
/// when the value is an integer). Unknown keys render as an empty string.
pub fn render(template: &str, vars: &BTreeMap<String, String>) -> String {
    let mut result = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            let mut buf = String::new();
            let mut closed = false;
            for ch in chars.by_ref() {
                if ch == '}' {
                    closed = true;
                    break;
                }
                buf.push(ch);
            }
            if !closed {
                result.push('{');
                result.push_str(&buf);
                continue;
            }
            let (key, spec) = match buf.split_once(':') {
                Some((k, sp)) => (k.trim(), Some(sp.trim())),
                None => (buf.trim(), None),
            };
            let val = vars.get(key).cloned().unwrap_or_default();
            let rendered = match spec {
                Some(sp) if !sp.is_empty() && sp.chars().all(|c| c == '0') => {
                    match val.parse::<i64>() {
                        Ok(number) => format!("{:0width$}", number, width = sp.len()),
                        Err(_) => val,
                    }
                }
                _ => val,
            };
            result.push_str(&rendered);
        } else {
            result.push(c);
        }
    }
    result
}

/// A variable bag used to render naming templates.
#[derive(Debug, Clone, Default)]
pub struct NamingContext {
    vars: BTreeMap<String, String>,
}

impl NamingContext {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.vars.insert(key.into(), value.into());
    }

    pub fn insert_opt<K, V>(&mut self, key: K, value: Option<V>)
    where
        K: Into<String>,
        V: Into<String>,
    {
        if let Some(value) = value {
            self.insert(key, value);
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.vars.get(key).map(String::as_str)
    }

    pub fn render(&self, template: &str) -> String {
        render(template, &self.vars)
    }

    pub fn vars(&self) -> &BTreeMap<String, String> {
        &self.vars
    }
}

/// Two-digit season number. Season 0 (specials) renders as `00`.
pub fn format_season(season: i32) -> String {
    format!("{season:02}")
}

/// Two-digit medium (disc) number.
pub fn format_medium(medium: i32) -> String {
    format!("{medium:02}")
}

/// Render the `episode` variable.
///
/// One episode renders as `01`. Multiple episodes render as `01-E02`, which
/// combined with the usual `S{season:00}E{episode}` template yields
/// `S01E01-E02`.
pub fn episode_var(episodes: &[i32]) -> String {
    match episodes {
        [] => String::new(),
        [single] => format!("{single:02}"),
        [first, rest @ ..] => {
            let mut out = format!("{first:02}");
            for episode in rest {
                out.push_str(&format!("-E{episode:02}"));
            }
            out
        }
    }
}

/// Full episode tag such as `S01E01-E02` or `S00E05`.
pub fn episode_tag(season: i32, episodes: &[i32]) -> String {
    format!("S{}E{}", format_season(season), episode_var(episodes))
}

// Default templates. Callers can pass any template to [`NamingContext::render`].

pub const MOVIE_FOLDER_TEMPLATE: &str = "{Movie Title} ({Release Year})";
pub const MOVIE_FILE_TEMPLATE: &str = "{Movie Title} ({Release Year}) [{Quality Full}]";
pub const SERIES_FILE_TEMPLATE: &str = "{Series Title} - S{season:00}E{episode}";
pub const SERIES_DATED_TEMPLATE: &str = "{Series Title} - {Air Date}";
pub const ANIME_FILE_TEMPLATE: &str = "{Series Title} - {absolute:000}";
pub const MUSIC_FILE_TEMPLATE: &str = "{track:00} - {Track Title}";
pub const MUSIC_FOLDER_TEMPLATE: &str = "{Artist}/{Album}";

/// Music file template including the `CD{medium:00}` folder only when the
/// release has more than one disc.
pub fn music_disc_template(disc_count: usize) -> &'static str {
    if disc_count > 1 {
        "CD{medium:00}/{track:00} - {Track Title}"
    } else {
        MUSIC_FILE_TEMPLATE
    }
}

/// Subtitle suffix such as `.fr.srt` or `.en.forced.srt`.
pub fn subtitle_suffix(lang: &str, forced: bool) -> String {
    if forced {
        format!(".{lang}.forced.srt")
    } else {
        format!(".{lang}.srt")
    }
}

/// Sidecar subtitle path next to `video`.
pub fn subtitle_path(video: &Path, lang: &str, forced: bool) -> PathBuf {
    let stem = video
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    video.with_file_name(format!("{stem}{}", subtitle_suffix(lang, forced)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_prefix_is_relaxed() {
        assert_eq!(sanitize_relaxed("CON"), "_CON");
        assert_eq!(sanitize_relaxed("COM1.mkv"), "_COM1.mkv");
    }

    #[test]
    fn trailing_after_truncate() {
        let input = format!("{} ", "a".repeat(254));
        let out = sanitize(&input).unwrap();
        assert!(out.len() <= 255);
        assert!(!out.ends_with(' '));
    }
}

/// User-configurable naming templates, one set per media type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Templates {
    pub movie_folder: String,
    pub movie_file: String,
    pub series_file: String,
    pub anime_file: String,
}

impl Default for Templates {
    fn default() -> Self {
        Self {
            movie_folder: MOVIE_FOLDER_TEMPLATE.to_string(),
            movie_file: MOVIE_FILE_TEMPLATE.to_string(),
            series_file: SERIES_FILE_TEMPLATE.to_string(),
            anime_file: ANIME_FILE_TEMPLATE.to_string(),
        }
    }
}

static TEMPLATES: std::sync::OnceLock<std::sync::RwLock<Templates>> = std::sync::OnceLock::new();

fn store() -> &'static std::sync::RwLock<Templates> {
    TEMPLATES.get_or_init(|| std::sync::RwLock::new(Templates::default()))
}

/// Current naming templates (a clone, so callers never hold the lock).
pub fn templates() -> Templates {
    store()
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// Replace the active naming templates.
pub fn set_templates(value: Templates) {
    if let Ok(mut guard) = store().write() {
        *guard = value;
    }
}
