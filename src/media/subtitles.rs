//! Subtitle providers.
//!
//! Three providers ship today. OpenSubtitles covers films and series and takes
//! its key from the settings table (or `ONERARRT_OPENSUBTITLES_API_KEY`).
//! Subdl covers both too, with a key from the settings table or
//! `ONERARRT_SUBDL_API_KEY`. Gestdown mirrors Addic7ed and needs no key, but
//! only answers for series episodes it knows. Adding a provider means one more
//! implementation of [`SubtitleProvider`] and one line in [`providers`].

use crate::db::SqlitePool;
use crate::domain::Error;
use async_trait::async_trait;
use sqlx::Row;

/// One subtitle a provider offers for a file.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SubtitleHit {
    /// Which provider serves the file, so the download asks the right one.
    pub provider: String,
    /// Provider-scoped identifier. Opaque outside the provider.
    pub id: String,
    pub language: String,
    pub title: String,
    pub release: Option<String>,
    pub downloads: i64,
    /// Frame rate the subtitle was authored for, when the provider says.
    pub fps: Option<f64>,
    pub hearing_impaired: bool,
    pub machine_translated: bool,
    pub uploader: Option<String>,
}

/// Everything a provider may use to find a subtitle.
pub struct SubtitleQuery<'a> {
    /// File name with its extension, which carries the release tags.
    pub file_name: &'a str,
    /// Title as the library knows it, without release tags.
    pub title: &'a str,
    pub language: &'a str,
    pub tmdb_id: Option<i64>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
}

#[async_trait]
pub trait SubtitleProvider: Send + Sync {
    fn name(&self) -> &'static str;
    async fn search(&self, query: &SubtitleQuery<'_>) -> Result<Vec<SubtitleHit>, Error>;
    async fn download(&self, id: &str) -> Result<Vec<u8>, Error>;
}

/// Every provider this server can use right now.
///
/// Keys live in the settings table so they survive a restart, with the
/// environment as a fallback for a server that has no database yet.
pub async fn providers(pool: Option<&SqlitePool>) -> Vec<Box<dyn SubtitleProvider>> {
    let mut out: Vec<Box<dyn SubtitleProvider>> = Vec::new();
    if let Some(opensubtitles) = OpenSubtitles::from_settings(pool).await {
        out.push(Box::new(opensubtitles));
    }
    if let Some(subdl) = Subdl::from_settings(pool).await {
        out.push(Box::new(subdl));
    }
    out.push(Box::new(Gestdown::from_env()));
    out
}

/// One stored secret, trimmed, treating an empty value as absent.
async fn setting(pool: Option<&SqlitePool>, key: &str) -> Option<String> {
    let pool = pool?;
    let value = sqlx::query_scalar::<_, String>("SELECT value FROM settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()?;
    let value = value.trim().to_string();
    (!value.is_empty()).then_some(value)
}

/// The provider names this server would query, for the settings screen.
pub async fn provider_names(pool: Option<&SqlitePool>) -> Vec<&'static str> {
    providers(pool).await.iter().map(|p| p.name()).collect()
}

/// Ask every provider and return what came back. A provider that fails is skipped,
/// because one dead source must not hide the others.
pub async fn search_all(query: &SubtitleQuery<'_>, pool: Option<&SqlitePool>) -> Vec<SubtitleHit> {
    let mut hits = Vec::new();
    for provider in providers(pool).await {
        match provider.search(query).await {
            Ok(mut found) => hits.append(&mut found),
            Err(error) => {
                tracing::warn!(provider = provider.name(), %error, "subtitle search failed");
            }
        }
    }
    hits
}

/// Fetch one subtitle from the provider that offered it.
pub async fn download(
    provider: &str,
    id: &str,
    pool: Option<&SqlitePool>,
) -> Result<Vec<u8>, Error> {
    let chosen = providers(pool)
        .await
        .into_iter()
        .find(|p| p.name() == provider)
        .ok_or_else(|| Error::Other(format!("unknown subtitle provider: {provider}")))?;
    chosen.download(id).await
}

/// Whether any provider can answer at all.
pub async fn any_available(pool: Option<&SqlitePool>) -> bool {
    !providers(pool).await.is_empty()
}

const USER_AGENT: &str = concat!("onerarrt/", env!("CARGO_PKG_VERSION"));

/// A show name without its trailing year, lowercased, for comparing names.
fn show_key(name: &str) -> String {
    name.split(" (")
        .next()
        .unwrap_or(name)
        .trim()
        .to_lowercase()
}

fn env_url(key: &str, default: &str) -> String {
    std::env::var(key)
        .unwrap_or_else(|_| default.to_string())
        .trim_end_matches('/')
        .to_string()
}

// ---------------------------------------------------------------- OpenSubtitles

pub struct OpenSubtitles {
    api_key: String,
    base_url: String,
    client: reqwest::Client,
}

impl OpenSubtitles {
    /// Build the provider from the stored key, then the environment. `None` without a key.
    pub async fn from_settings(pool: Option<&SqlitePool>) -> Option<OpenSubtitles> {
        let api_key = match setting(pool, "subtitles_opensubtitles_api_key").await {
            Some(key) => key,
            None => {
                let key = std::env::var("ONERARRT_OPENSUBTITLES_API_KEY").ok()?;
                let key = key.trim().to_string();
                if key.is_empty() {
                    return None;
                }
                key
            }
        };
        Some(OpenSubtitles {
            api_key,
            base_url: env_url(
                "ONERARRT_OPENSUBTITLES_BASE_URL",
                "https://api.opensubtitles.com",
            ),
            client: reqwest::Client::new(),
        })
    }
}

#[async_trait]
impl SubtitleProvider for OpenSubtitles {
    fn name(&self) -> &'static str {
        "opensubtitles"
    }

    async fn search(&self, query: &SubtitleQuery<'_>) -> Result<Vec<SubtitleHit>, Error> {
        let mut url = reqwest::Url::parse(&format!("{}/api/v1/subtitles", self.base_url))
            .map_err(|e| Error::Other(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("query", query.file_name)
            .append_pair("languages", query.language);
        let resp = self
            .client
            .get(url)
            .header("Api-Key", &self.api_key)
            .header("User-Agent", USER_AGENT)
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
            let language = attrs["language"]
                .as_str()
                .unwrap_or(query.language)
                .to_string();
            let title = attrs["feature_details"]["title"]
                .as_str()
                .or_else(|| attrs["release"].as_str())
                .unwrap_or("")
                .to_string();
            let release = attrs["release"].as_str().map(str::to_string);
            let downloads = attrs["download_count"].as_i64().unwrap_or(0);
            let fps = attrs["fps"].as_f64().filter(|fps| *fps > 1.0);
            let hearing_impaired = attrs["hearing_impaired"].as_bool().unwrap_or(false);
            let machine_translated = attrs["machine_translated"].as_bool().unwrap_or(false);
            let uploader = attrs["uploader"]["name"].as_str().map(str::to_string);
            for file in attrs["files"].as_array().into_iter().flatten() {
                let Some(file_id) = file["file_id"].as_i64() else {
                    continue;
                };
                hits.push(SubtitleHit {
                    provider: self.name().to_string(),
                    id: file_id.to_string(),
                    language: language.clone(),
                    title: title.clone(),
                    release: release.clone(),
                    downloads,
                    fps,
                    hearing_impaired,
                    machine_translated,
                    uploader: uploader.clone(),
                });
            }
        }
        hits.truncate(25);
        Ok(hits)
    }

    async fn download(&self, id: &str) -> Result<Vec<u8>, Error> {
        let file_id: i64 = id
            .parse()
            .map_err(|_| Error::Other(format!("opensubtitles file id is not a number: {id}")))?;
        let resp = self
            .client
            .post(format!("{}/api/v1/download", self.base_url))
            .header("Api-Key", &self.api_key)
            .header("User-Agent", USER_AGENT)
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
            .header("User-Agent", USER_AGENT)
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

// --------------------------------------------------------------------- Gestdown

/// Gestdown serves the Addic7ed catalogue as JSON. No key, series only.
pub struct Gestdown {
    base_url: String,
    client: reqwest::Client,
}

impl Gestdown {
    pub fn from_env() -> Gestdown {
        Gestdown {
            base_url: env_url("ONERARRT_GESTDOWN_BASE_URL", "https://api.gestdown.info"),
            client: reqwest::Client::new(),
        }
    }

    /// Addic7ed names its languages in English. An unknown code means no results.
    fn language_name(code: &str) -> Option<&'static str> {
        Some(match code.split(['-', '_']).next().unwrap_or(code) {
            "ar" => "Arabic",
            "bg" => "Bulgarian",
            "ca" => "Catalan",
            "zh" => "Chinese (simplified)",
            "hr" => "Croatian",
            "cs" => "Czech",
            "da" => "Danish",
            "nl" => "Dutch",
            "en" => "English",
            "et" => "Estonian",
            "fa" => "Persian",
            "fi" => "Finnish",
            "fr" => "French",
            "de" => "German",
            "el" => "Greek",
            "he" => "Hebrew",
            "hi" => "Hindi",
            "hu" => "Hungarian",
            "id" => "Indonesian",
            "it" => "Italian",
            "ja" => "Japanese",
            "ko" => "Korean",
            "lv" => "Latvian",
            "lt" => "Lithuanian",
            "ms" => "Malay",
            "no" => "Norwegian",
            "pl" => "Polish",
            "pt" => "Portuguese",
            "ro" => "Romanian",
            "ru" => "Russian",
            "sr" => "Serbian",
            "sk" => "Slovak",
            "sl" => "Slovenian",
            "es" => "Spanish",
            "sv" => "Swedish",
            "th" => "Thai",
            "tr" => "Turkish",
            "uk" => "Ukrainian",
            "vi" => "Vietnamese",
            _ => return None,
        })
    }

    /// The Gestdown show id for this series, chosen by TMDB id when both sides have one.
    async fn show_id(&self, query: &SubtitleQuery<'_>) -> Option<String> {
        let mut url = reqwest::Url::parse(&format!("{}/shows/search/", self.base_url)).ok()?;
        url.path_segments_mut().ok()?.push(query.title);
        let resp = self.client.get(url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let value: serde_json::Value = resp.json().await.ok()?;
        let shows = value["shows"].as_array()?;
        let wanted = query.tmdb_id;
        let wanted_name = show_key(query.title);
        let exact = shows
            .iter()
            .find(|show| wanted.is_some() && show["tmdbId"].as_i64() == wanted);
        // Gestdown names a show with its first air year (`Attack on Titan (2013)`),
        // so compare on the part before the year.
        let chosen = exact.or_else(|| {
            shows.iter().find(|show| {
                show["name"]
                    .as_str()
                    .map(|name| show_key(name) == wanted_name)
                    .unwrap_or(false)
            })
        });
        chosen?
            .get("id")
            .and_then(|id| id.as_str())
            .map(str::to_string)
    }
}

#[async_trait]
impl SubtitleProvider for Gestdown {
    fn name(&self) -> &'static str {
        "gestdown"
    }

    async fn search(&self, query: &SubtitleQuery<'_>) -> Result<Vec<SubtitleHit>, Error> {
        let (Some(season), Some(episode)) = (query.season, query.episode) else {
            return Ok(Vec::new());
        };
        let Some(language) = Self::language_name(query.language) else {
            return Ok(Vec::new());
        };
        let Some(show) = self.show_id(query).await else {
            return Ok(Vec::new());
        };
        let url = format!(
            "{}/subtitles/get/{show}/{season}/{episode}/{}",
            self.base_url,
            urlencode(language)
        );
        let resp = self
            .client
            .get(&url)
            .header("User-Agent", USER_AGENT)
            .send()
            .await
            .map_err(|e| Error::Other(format!("gestdown search failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(Error::Other(format!("gestdown returned {}", resp.status())));
        }
        let value: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("gestdown JSON error: {e}")))?;
        let mut hits = Vec::new();
        for item in value["matchingSubtitles"].as_array().into_iter().flatten() {
            let Some(id) = item["subtitleId"].as_str() else {
                continue;
            };
            hits.push(SubtitleHit {
                provider: self.name().to_string(),
                id: id.to_string(),
                language: query.language.to_string(),
                title: query.title.to_string(),
                release: item["version"].as_str().map(str::to_string),
                downloads: item["downloadCount"].as_i64().unwrap_or(0),
                fps: None,
                hearing_impaired: item["hearingImpaired"].as_bool().unwrap_or(false),
                machine_translated: false,
                uploader: item["source"].as_str().map(str::to_string),
            });
        }
        hits.truncate(25);
        Ok(hits)
    }

    async fn download(&self, id: &str) -> Result<Vec<u8>, Error> {
        let url = format!("{}/subtitles/download/{}", self.base_url, urlencode(id));
        let resp = self
            .client
            .get(&url)
            .header("User-Agent", USER_AGENT)
            .send()
            .await
            .map_err(|e| Error::Other(format!("gestdown download failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(Error::Other(format!(
                "gestdown download returned {}",
                resp.status()
            )));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| Error::Other(format!("gestdown body error: {e}")))?;
        Ok(bytes.to_vec())
    }
}

// ----------------------------------------------------------------------- Subdl

/// Subdl indexes films and series and hands back a zip archive per subtitle.
///
/// The archive often holds an ASS script, so [`crate::media::subtitle_formats`]
/// unpacks and rewrites it before anything reaches the disk.
pub struct Subdl {
    api_key: String,
    base_url: String,
    download_url: String,
    client: reqwest::Client,
}

impl Subdl {
    /// Build the provider from the stored key, then the environment.
    pub async fn from_settings(pool: Option<&SqlitePool>) -> Option<Subdl> {
        let api_key = match setting(pool, "subtitles_subdl_api_key").await {
            Some(key) => key,
            None => {
                let key = std::env::var("ONERARRT_SUBDL_API_KEY").ok()?;
                let key = key.trim().to_string();
                if key.is_empty() {
                    return None;
                }
                key
            }
        };
        Some(Subdl {
            api_key,
            base_url: env_url("ONERARRT_SUBDL_BASE_URL", "https://api.subdl.com"),
            download_url: env_url("ONERARRT_SUBDL_DOWNLOAD_URL", "https://dl.subdl.com"),
            client: reqwest::Client::new(),
        })
    }

    /// Subdl names languages with the two-letter code, in capitals.
    fn language_code(code: &str) -> Option<String> {
        let base = code.split(['-', '_']).next().unwrap_or(code).trim();
        (base.len() == 2 && base.chars().all(|c| c.is_ascii_alphabetic()))
            .then(|| base.to_ascii_uppercase())
    }

    /// The archive path of one hit, without the key it arrived with.
    fn path_of(url: &str) -> String {
        url.split('?').next().unwrap_or(url).to_string()
    }
}

#[async_trait]
impl SubtitleProvider for Subdl {
    fn name(&self) -> &'static str {
        "subdl"
    }

    async fn search(&self, query: &SubtitleQuery<'_>) -> Result<Vec<SubtitleHit>, Error> {
        let Some(language) = Self::language_code(query.language) else {
            return Ok(Vec::new());
        };
        let episode = matches!((query.season, query.episode), (Some(_), Some(_)));
        if !episode && query.title.trim().is_empty() {
            return Ok(Vec::new());
        }
        let mut url = reqwest::Url::parse(&format!("{}/api/v1/subtitles", self.base_url))
            .map_err(|e| Error::Other(format!("subdl base url: {e}")))?;
        {
            let mut params = url.query_pairs_mut();
            params.append_pair("api_key", &self.api_key);
            params.append_pair("languages", &language);
            params.append_pair("subs_per_page", "30");
            match query.tmdb_id {
                Some(id) => params.append_pair("tmdb_id", &id.to_string()),
                None => params.append_pair("film_name", query.title),
            };
            if episode {
                params.append_pair("type", "tv");
                if let Some(season) = query.season {
                    params.append_pair("season_number", &season.to_string());
                }
                if let Some(number) = query.episode {
                    params.append_pair("episode_number", &number.to_string());
                }
            } else {
                params.append_pair("type", "movie");
            }
        }
        let resp = self
            .client
            .get(url)
            .header("User-Agent", USER_AGENT)
            .send()
            .await
            .map_err(|e| Error::Other(format!("subdl search failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(Error::Other(format!("subdl returned {}", resp.status())));
        }
        let value: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| Error::Other(format!("subdl JSON error: {e}")))?;
        let mut hits = Vec::new();
        for item in value["subtitles"].as_array().into_iter().flatten() {
            let Some(link) = item["url"].as_str() else {
                continue;
            };
            // A season pack answers an episode query, but it carries every
            // episode and cannot be dropped next to one file.
            if episode && item["full_season"].as_bool().unwrap_or(false) {
                continue;
            }
            let fps = item["fps"].as_f64().filter(|fps| *fps > 1.0);
            hits.push(SubtitleHit {
                provider: self.name().to_string(),
                id: Self::path_of(link),
                language: item["language"]
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| query.language.to_string()),
                title: query.title.to_string(),
                release: item["release_name"].as_str().map(str::to_string),
                downloads: item["downloads"].as_i64().unwrap_or(0),
                fps,
                hearing_impaired: item["hi"].as_bool().unwrap_or(false),
                machine_translated: false,
                uploader: item["author"].as_str().map(str::to_string),
            });
        }
        hits.truncate(25);
        Ok(hits)
    }

    async fn download(&self, id: &str) -> Result<Vec<u8>, Error> {
        let path = Self::path_of(id);
        let url = format!(
            "{}{}?api_key={}",
            self.download_url,
            path,
            urlencode(&self.api_key)
        );
        let resp = self
            .client
            .get(&url)
            .header("User-Agent", USER_AGENT)
            .send()
            .await
            .map_err(|e| Error::Other(format!("subdl download failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(Error::Other(format!(
                "subdl download returned {}",
                resp.status()
            )));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| Error::Other(format!("subdl body error: {e}")))?;
        let (plain, _) = crate::media::subtitle_formats::plain(&bytes)
            .ok_or_else(|| Error::Other("subdl returned no readable subtitle".to_string()))?;
        Ok(plain)
    }
}

/// Percent-encode everything a path segment cannot carry.
fn urlencode(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
                c.to_string()
            } else {
                c.to_string().bytes().map(|b| format!("%{b:02X}")).collect()
            }
        })
        .collect()
}

/// Everything a subtitle search needs about the file it will play with.
pub struct MediaFacts {
    pub path: String,
    /// The show name an episode belongs to. Providers that index whole series
    /// search by it, because a release file name matches nothing there.
    pub show: String,
    pub tmdb_id: Option<i64>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub duration: Option<f64>,
    pub fps: Option<f64>,
}

pub async fn media_facts(pool: &SqlitePool, item_id: &str) -> Result<MediaFacts, Error> {
    let row = sqlx::query(
        "SELECT m.path, m.title, json_extract(m.metadata_json, '$.tmdb_id') AS tmdb_id,
                (SELECT e.season FROM episodes e WHERE e.path = m.path ORDER BY e.episode LIMIT 1) AS season,
                (SELECT e.episode FROM episodes e WHERE e.path = m.path ORDER BY e.episode LIMIT 1) AS episode
         FROM media_items m WHERE m.id = ?",
    )
    .bind(item_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| Error::Db(e.to_string()))?
    .ok_or_else(|| Error::NotFound(format!("item not found: {item_id}")))?;
    let path: String = row.get("path");
    let title: String = row
        .try_get::<Option<String>, _>("title")
        .ok()
        .flatten()
        .unwrap_or_default();
    let season: Option<i64> = row.try_get("season").ok().flatten();
    let episode: Option<i64> = row.try_get("episode").ok().flatten();
    let show = match (season, episode) {
        (Some(_), Some(_)) => {
            crate::media::metadata::series_folder(&path).unwrap_or_else(|| title.clone())
        }
        _ => title.clone(),
    };
    Ok(MediaFacts {
        duration: crate::media::ffprobe::duration_seconds(&path),
        fps: crate::media::ffprobe::video_fps(&path),
        tmdb_id: row.try_get("tmdb_id").ok().flatten(),
        season,
        episode,
        path,
        show,
    })
}

/// The provider query for one file: the release name scores, the title and episode find.
pub fn provider_query<'a>(
    facts: &'a MediaFacts,
    name: &'a str,
    language: &'a str,
) -> crate::media::subtitles::SubtitleQuery<'a> {
    crate::media::subtitles::SubtitleQuery {
        file_name: name,
        title: if facts.show.is_empty() {
            name
        } else {
            &facts.show
        },
        language,
        tmdb_id: facts.tmdb_id,
        season: facts.season,
        episode: facts.episode,
    }
}

/// Write a subtitle next to its video file and record it, returning its path.
pub async fn write_sidecar(
    pool: &SqlitePool,
    media_path: &str,
    language: &str,
    bytes: &[u8],
) -> Result<String, Error> {
    let media = std::path::Path::new(media_path);
    let stem = media
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "subtitle".to_string());
    let extension = if String::from_utf8_lossy(bytes)
        .trim_start()
        .starts_with("WEBVTT")
    {
        "vtt"
    } else {
        "srt"
    };
    let sidecar = media.with_file_name(format!("{stem}.{language}.{extension}"));
    std::fs::write(&sidecar, bytes)?;
    let path = sidecar.to_string_lossy().to_string();
    sqlx::query("INSERT OR REPLACE INTO subtitles (path, language, format) VALUES (?, ?, ?)")
        .bind(&path)
        .bind(language)
        .bind(extension)
        .execute(pool)
        .await
        .map_err(|e| Error::Db(e.to_string()))?;
    Ok(path)
}

/// Languages the server fetches subtitles for, from the `subtitle_languages`
/// setting (`fr,en`). Empty when the feature is off.
pub async fn subtitle_languages(pool: &SqlitePool) -> Vec<String> {
    let value: Option<String> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'subtitle_languages'")
            .fetch_optional(pool)
            .await
            .ok()
            .flatten();
    let codes: Vec<String> = value
        .unwrap_or_default()
        .split(',')
        .map(|code| code.trim().to_ascii_lowercase())
        .filter(|code| !code.is_empty())
        .collect();
    if !codes.is_empty() {
        return codes;
    }
    // No list saved: fetch the language the interface is read in, so a fresh install
    // still gets subtitles on import.
    let ui: Option<String> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'ui_language'")
            .fetch_optional(pool)
            .await
            .ok()
            .flatten();
    ui.and_then(|code| crate::domain::languages::normalize(&code))
        .map(|code| code.to_string())
        .into_iter()
        .collect()
}

/// Fetch the best subtitle of each configured language for a freshly imported
/// file, repairing a frame-rate difference on the way. Best effort: a failure
/// only logs, it never blocks an import.
pub async fn auto_fetch(pool: &SqlitePool, item_id: &str) {
    if !crate::media::subtitles::any_available(Some(pool)).await {
        return;
    }
    let languages = subtitle_languages(pool).await;
    if languages.is_empty() {
        return;
    }
    let Ok(facts) = media_facts(pool, item_id).await else {
        return;
    };
    let name = std::path::Path::new(&facts.path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let media = crate::media::subtitle_match::MediaRef {
        name: &name,
        duration: facts.duration,
        fps: facts.fps,
    };
    for language in languages {
        if has_subtitle(pool, &facts.path, &language).await {
            continue;
        }
        let hits = crate::media::subtitles::search_all(
            &provider_query(&facts, &name, &language),
            Some(pool),
        )
        .await;
        let best = hits
            .iter()
            .map(|hit| {
                let score = crate::media::subtitle_match::score(
                    media,
                    crate::media::subtitle_match::HitRef {
                        release: hit.release.as_deref(),
                        fps: hit.fps,
                        downloads: hit.downloads,
                    },
                );
                (score.score, hit)
            })
            .filter(|(score, _)| *score >= AUTO_MIN_SCORE)
            .max_by_key(|(score, _)| *score);
        let Some((_, hit)) = best else {
            tracing::debug!(item = item_id, %language, "no subtitle matched the file");
            continue;
        };
        let Ok(bytes) = crate::media::subtitles::download(&hit.provider, &hit.id, Some(pool)).await
        else {
            continue;
        };
        let bytes = crate::media::subtitle_match::fps_factor(facts.fps, hit.fps)
            .and_then(|factor| crate::media::subtitle_match::retime(&bytes, factor))
            .unwrap_or(bytes);
        match write_sidecar(pool, &facts.path, &language, &bytes).await {
            Ok(path) => tracing::info!(item = item_id, %language, path, "subtitle fetched"),
            Err(error) => tracing::warn!(item = item_id, %language, ?error, "subtitle not written"),
        }
    }
}

/// A subtitle in that language already sits next to the file.
async fn has_subtitle(pool: &SqlitePool, media_path: &str, language: &str) -> bool {
    let media = std::path::Path::new(media_path);
    let stem = media
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let prefix = media.with_file_name(format!("{stem}.{language}."));
    let like = format!("{}%", prefix.to_string_lossy());
    sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM subtitles WHERE path LIKE ? AND language = ?",
    )
    .bind(&like)
    .bind(language)
    .fetch_one(pool)
    .await
    .unwrap_or(0)
        > 0
}

/// Below this score a subtitle is a guess, not a match.
const AUTO_MIN_SCORE: u32 = 60;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_show_name_compares_without_its_year() {
        assert_eq!(show_key("Attack on Titan (2013)"), "attack on titan");
        assert_eq!(show_key("  Attack on Titan "), "attack on titan");
    }

    #[test]
    fn language_codes_map_to_the_names_addic7ed_uses() {
        assert_eq!(Gestdown::language_name("fr"), Some("French"));
        assert_eq!(Gestdown::language_name("pt-BR"), Some("Portuguese"));
        assert_eq!(Gestdown::language_name("zz"), None);
    }

    #[test]
    fn path_segments_are_percent_encoded() {
        assert_eq!(urlencode("French"), "French");
        assert_eq!(
            urlencode("Chinese (simplified)"),
            "Chinese%20%28simplified%29"
        );
    }

    #[tokio::test]
    async fn the_registry_always_offers_gestdown() {
        assert!(provider_names(None).await.contains(&"gestdown"));
    }

    #[test]
    fn subdl_names_languages_in_capitals() {
        assert_eq!(Subdl::language_code("fr"), Some("FR".to_string()));
        assert_eq!(Subdl::language_code("pt-BR"), Some("PT".to_string()));
        assert_eq!(Subdl::language_code("english"), None);
    }

    #[test]
    fn a_subdl_link_keeps_its_path_only() {
        assert_eq!(
            Subdl::path_of("/subtitle/1-2.zip?api_key=secret"),
            "/subtitle/1-2.zip"
        );
    }
}
