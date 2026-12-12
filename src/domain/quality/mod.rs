//! Quality profiles, custom formats and deterministic release scoring.
//!
//! A profile is loaded from TOML, either from disk or from the built-in set in
//! `src/domain/quality/profiles`. Scoring is pure: the same profile and release always
//! produce the same score and the same rejection reason.
//!
//! # Example
//!
//! ```no_run
//! use onerarrt::indexers::Release;
//! use onerarrt::quality::{QualityProfile, score};
//!
//! let profile = QualityProfile::from_toml_str(r#"
//! name = "HD 1080p"
//! allowed = ["720p", "1080p"]
//! [[custom_formats]]
//! name = "x265"
//! score = 10
//! video_codec = "x265"
//! "#).unwrap();
//!
//! let release = Release {
//!     title: "Movie.2020.1080p.WEB-DL.x265-GROUP".to_string(),
//!     download_url: "https://indexer/download/1".to_string(),
//!     size: 2_000_000_000,
//!     indexer: "demo".to_string(),
//!     quality_hint: None,
//!     magnet: None,
//! };
//!
//! let result = score(&profile, &release);
//! assert_eq!(result.total, 10);
//! assert!(result.rejected.is_none());
//! ```

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::domain::Error;
use crate::domain::Release;

pub const KB: u64 = 1_000;
pub const MB: u64 = 1_000 * KB;
pub const GB: u64 = 1_000 * MB;
pub const TB: u64 = 1_000 * GB;

/// Resolution tier used by a profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Quality {
    Unknown,
    Sd480p,
    Sd576p,
    Hd720p,
    Hd1080p,
    Uhd2160p,
    Uhd4320p,
}

impl Quality {
    pub const ALL: [Quality; 7] = [
        Quality::Unknown,
        Quality::Sd480p,
        Quality::Sd576p,
        Quality::Hd720p,
        Quality::Hd1080p,
        Quality::Uhd2160p,
        Quality::Uhd4320p,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Quality::Unknown => "unknown",
            Quality::Sd480p => "480p",
            Quality::Sd576p => "576p",
            Quality::Hd720p => "720p",
            Quality::Hd1080p => "1080p",
            Quality::Uhd2160p => "2160p",
            Quality::Uhd4320p => "4320p",
        }
    }

    /// Parse a human quality label such as `1080p`, `4K` or `UHD`.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "unknown" => Some(Quality::Unknown),
            "480p" | "sd" | "sdtv" | "dvd" => Some(Quality::Sd480p),
            "576p" => Some(Quality::Sd576p),
            "720p" | "hd720p" | "hd" => Some(Quality::Hd720p),
            "1080p" | "hd1080p" | "fullhd" | "full-hd" => Some(Quality::Hd1080p),
            "2160p" | "4k" | "uhd" | "uhd2160p" => Some(Quality::Uhd2160p),
            "4320p" | "8k" | "uhd4320p" => Some(Quality::Uhd4320p),
            _ => None,
        }
    }

    /// Best-effort resolution detection from a release title.
    pub fn detect(title: &str) -> Self {
        let lower = title.to_ascii_lowercase();
        if lower.contains("4320p") || lower.contains("8k") {
            Quality::Uhd4320p
        } else if lower.contains("2160p") || lower.contains("4k") || lower.contains("uhd") {
            Quality::Uhd2160p
        } else if lower.contains("1080p") {
            Quality::Hd1080p
        } else if lower.contains("720p") {
            Quality::Hd720p
        } else if lower.contains("576p") {
            Quality::Sd576p
        } else if lower.contains("480p") {
            Quality::Sd480p
        } else {
            Quality::Unknown
        }
    }
}

impl fmt::Display for Quality {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for Quality {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl std::str::FromStr for Quality {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Quality::parse(value).ok_or_else(|| Error::Other(format!("unknown quality: {value}")))
    }
}

/// Inclusive byte range for one quality tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeRange {
    pub min: u64,
    pub max: u64,
}

impl SizeRange {
    pub fn contains(self, size: u64) -> bool {
        size >= self.min && size <= self.max
    }
}

impl Default for SizeRange {
    fn default() -> Self {
        Self {
            min: 0,
            max: u64::MAX,
        }
    }
}

/// Parse `1.5GB`, `700 MB`, `2GiB` or a plain byte count.
pub fn parse_size(input: &str) -> Option<u64> {
    let text = input.trim().to_ascii_lowercase();
    if text.is_empty() {
        return None;
    }
    let split = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ' '))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let number: f64 = number.trim().parse().ok()?;
    if !number.is_finite() || number < 0.0 {
        return None;
    }
    let multiplier = match unit.trim() {
        "" | "b" => 1,
        "kb" => KB,
        "kib" => 1_024,
        "mb" => MB,
        "mib" => 1_024 * 1_024,
        "gb" => GB,
        "gib" => 1_024 * 1_024 * 1_024,
        "tb" => TB,
        "tib" => 1_024 * 1_024 * 1_024 * 1_024,
        _ => return None,
    };
    Some((number * multiplier as f64) as u64)
}

/// One custom format rule. All configured criteria must match (logical AND).
#[derive(Debug, Clone)]
pub struct CustomFormat {
    pub name: String,
    pub score: i32,
    pub forbidden: bool,
    matcher: Matcher,
}

/// A profile loaded from TOML.
#[derive(Debug, Clone)]
pub struct QualityProfile {
    pub name: String,
    pub cutoff: Option<Quality>,
    /// Allowed qualities in preference order, best last.
    pub allowed: Vec<Quality>,
    pub upgrade_allowed: bool,
    pub sizes: BTreeMap<Quality, SizeRange>,
    /// Allowed language codes such as `en`, `ja`, `multi`.
    pub languages: Vec<String>,
    /// When true, a release without a language tag is rejected.
    pub language_strict: bool,
    /// Audio languages every release must carry, e.g. `["en", "es-419"]`.
    /// A release name with no tag for one of them is rejected, and a real file
    /// is probed after download, so a `MULTi` title that lies does not land.
    pub required_audio: Vec<String>,
    /// Ordered language preferences. The first tier a release satisfies sets
    /// its bonus, and a release matching no tier is rejected. Empty means the
    /// profile has no language preference of its own.
    pub language_tiers: Vec<LanguageTier>,
    pub custom_formats: Vec<CustomFormat>,
}

/// One step of a language preference list: "French audio" first, "French
/// subtitles over the original audio" as the fallback.
///
/// A tier matches when every non-empty list finds one satisfying tag. `audio`
/// reads the spoken languages (`FRENCH`, `TRUEFRENCH`, `MULTI`), `subs` reads
/// subtitle tags (`VOSTFR`, `SUBFRENCH`), so a VOSTFR release does not count as
/// French audio. `multi` satisfies any language, the way the *arrs read a MULTi
/// release. A tier with both lists empty matches anything, which makes it a
/// catch-all.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanguageTier {
    /// Shown in the score reason, e.g. "French audio".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Added to the release score when this is the first tier it satisfies.
    #[serde(default)]
    pub score: i32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subs: Vec<String>,
}

impl LanguageTier {
    fn matches(&self, features: &Features<'_>) -> bool {
        self.audio
            .iter()
            .all(|want| language_satisfies(want, &features.audio))
            && self
                .subs
                .iter()
                .all(|want| language_satisfies(want, &features.subs))
    }
}

/// Result of scoring one release against one profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Score {
    /// Sum of all matched, non-forbidden custom format scores.
    pub total: i32,
    /// Names of matched, non-forbidden formats.
    pub matched_formats: Vec<String>,
    /// Set when the release must not be grabbed.
    pub rejected: Option<String>,
    /// Human readable explanation, always set.
    pub reason: String,
}

impl QualityProfile {
    /// Parse a profile from a TOML body.
    pub fn from_toml_str(body: &str) -> Result<Self, Error> {
        let def: ProfileDef =
            toml::from_str(body).map_err(|e| Error::Other(format!("profile toml: {e}")))?;
        Self::from_def(def)
    }

    /// Read and parse one TOML profile file.
    pub fn from_toml_file(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        let body = std::fs::read_to_string(path)
            .map_err(|e| Error::Other(format!("read profile {}: {e}", path.display())))?;
        Self::from_toml_str(&body)
    }

    /// Load every `*.toml` profile in a directory, sorted by file name.
    pub fn load_dir(dir: impl AsRef<Path>) -> Result<Vec<Self>, Error> {
        let dir = dir.as_ref();
        let entries = std::fs::read_dir(dir)
            .map_err(|e| Error::Other(format!("read profile dir {}: {e}", dir.display())))?;
        let mut paths = Vec::new();
        for entry in entries {
            let entry = entry
                .map_err(|e| Error::Other(format!("read profile dir {}: {e}", dir.display())))?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("toml") {
                paths.push(path);
            }
        }
        paths.sort();
        let mut profiles = Vec::with_capacity(paths.len());
        for path in paths {
            profiles.push(Self::from_toml_file(path)?);
        }
        Ok(profiles)
    }

    /// Whether a release quality is accepted by this profile.
    pub fn allows(&self, quality: Quality) -> bool {
        self.allowed.contains(&quality)
    }

    /// Whether a quality reaches the configured cutoff.
    pub fn cutoff_reached(&self, quality: Quality) -> bool {
        self.cutoff.is_some_and(|cutoff| quality >= cutoff)
    }

    /// Score one release against this profile.
    pub fn score(&self, release: &Release) -> Score {
        score(self, release)
    }

    fn from_def(def: ProfileDef) -> Result<Self, Error> {
        if def.name.trim().is_empty() {
            return Err(Error::Other("profile name is empty".to_string()));
        }

        let mut allowed = Vec::new();
        for raw in &def.allowed {
            let quality = Quality::parse(raw)
                .ok_or_else(|| Error::Other(format!("{}: unknown quality {raw}", def.name)))?;
            if !allowed.contains(&quality) {
                allowed.push(quality);
            }
        }
        if allowed.is_empty() {
            allowed.extend(Quality::ALL);
        }

        let cutoff = match def.cutoff {
            Some(ref raw) => Some(Quality::parse(raw).ok_or_else(|| {
                Error::Other(format!("{}: unknown cutoff quality {raw}", def.name))
            })?),
            None => None,
        };

        let mut sizes = BTreeMap::new();
        for (raw, range) in &def.sizes {
            let quality = Quality::parse(raw)
                .ok_or_else(|| Error::Other(format!("{}: unknown quality {raw}", def.name)))?;
            let min = match &range.min {
                Some(value) => value
                    .bytes()
                    .ok_or_else(|| Error::Other(format!("{}: bad min size for {raw}", def.name)))?,
                None => 0,
            };
            let max = match &range.max {
                Some(value) => value
                    .bytes()
                    .ok_or_else(|| Error::Other(format!("{}: bad max size for {raw}", def.name)))?,
                None => u64::MAX,
            };
            if min > max {
                return Err(Error::Other(format!(
                    "{}: min size greater than max size for {raw}",
                    def.name
                )));
            }
            sizes.insert(quality, SizeRange { min, max });
        }

        let mut languages = Vec::new();
        for raw in &def.languages {
            let language = normalize_language(raw)
                .ok_or_else(|| Error::Other(format!("{}: unknown language {raw}", def.name)))?;
            if !languages.iter().any(|item| item == language) {
                languages.push(language.to_string());
            }
        }

        let mut required_audio = Vec::new();
        for raw in &def.required_audio {
            let language = normalize_language(raw).ok_or_else(|| {
                Error::Other(format!(
                    "{}: unknown required audio language {raw}",
                    def.name
                ))
            })?;
            if !required_audio.iter().any(|item| item == language) {
                required_audio.push(language.to_string());
            }
        }

        let mut custom_formats = Vec::with_capacity(def.custom_formats.len());
        for format in &def.custom_formats {
            custom_formats.push(CustomFormat {
                name: format.name.clone(),
                score: format.score,
                forbidden: format.forbidden,
                matcher: Matcher::build(format)?,
            });
        }

        let mut language_tiers = Vec::with_capacity(def.language_tiers.len());
        for tier in &def.language_tiers {
            let mut audio = Vec::new();
            for raw in &tier.audio {
                let language = normalize_language(raw).ok_or_else(|| {
                    Error::Other(format!("{}: unknown tier audio language {raw}", def.name))
                })?;
                if !audio.iter().any(|item: &String| item == language) {
                    audio.push(language.to_string());
                }
            }
            let mut subs = Vec::new();
            for raw in &tier.subs {
                let language = normalize_language(raw).ok_or_else(|| {
                    Error::Other(format!(
                        "{}: unknown tier subtitle language {raw}",
                        def.name
                    ))
                })?;
                if !subs.iter().any(|item: &String| item == language) {
                    subs.push(language.to_string());
                }
            }
            language_tiers.push(LanguageTier {
                name: tier
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_string),
                score: tier.score,
                audio,
                subs,
            });
        }

        Ok(Self {
            name: def.name,
            cutoff,
            allowed,
            upgrade_allowed: def.upgrade_allowed,
            sizes,
            languages,
            language_strict: def.language_strict,
            required_audio,
            language_tiers,
            custom_formats,
        })
    }

    /// The first language tier this release satisfies, with its index.
    fn tier(&self, features: &Features<'_>) -> Option<(usize, &LanguageTier)> {
        self.language_tiers
            .iter()
            .enumerate()
            .find(|(_, tier)| tier.matches(features))
    }

    /// Audio languages a release must really carry once downloaded: the ones
    /// its matched language tier asks for. A subtitle-only tier asks for none,
    /// so the French-subtitles fallback is not refused at import for having no
    /// French audio.
    pub fn required_audio_for(&self, title: &str) -> Vec<String> {
        let features = Features::extract(title, None);
        match self.tier(&features) {
            Some((_, tier)) => tier.audio.clone(),
            None => self.required_audio.clone(),
        }
    }

    fn reject_reason(&self, features: &Features<'_>, size: u64) -> Option<String> {
        if !self.allowed.contains(&features.quality) {
            return Some(format!("quality not allowed: {}", features.quality));
        }
        if let Some(range) = self.sizes.get(&features.quality) {
            if size < range.min {
                return Some(format!(
                    "size below minimum for {}: {size} < {}",
                    features.quality, range.min
                ));
            }
            if size > range.max {
                return Some(format!(
                    "size above maximum for {}: {size} > {}",
                    features.quality, range.max
                ));
            }
        }
        if !self.languages.is_empty() {
            for language in &features.audio {
                if !self
                    .languages
                    .iter()
                    .any(|allowed| allowed.as_str() == *language)
                {
                    return Some(format!("language not allowed: {language}"));
                }
            }
            if self.language_strict && features.audio.is_empty() {
                return Some("no language tag".to_string());
            }
        }
        if let Some(missing) = self
            .required_audio
            .iter()
            .find(|want| !language_satisfies(want, &features.audio))
        {
            return Some(format!("missing required audio: {missing}"));
        }
        if !self.language_tiers.is_empty() && self.tier(features).is_none() {
            let seen = features
                .audio
                .iter()
                .chain(features.subs.iter())
                .copied()
                .collect::<Vec<_>>();
            let seen = if seen.is_empty() {
                "no language tag".to_string()
            } else {
                seen.join(", ")
            };
            return Some(format!("language not preferred: {seen}"));
        }
        None
    }
}

/// Score a release against a profile.
pub fn score(profile: &QualityProfile, release: &Release) -> Score {
    let features = Features::extract(&release.title, release.quality_hint.as_deref());

    let mut total = 0;
    let mut matched_formats = Vec::new();
    let mut forbidden = None;
    for format in &profile.custom_formats {
        if format.matcher.matches(&features) {
            if format.forbidden {
                forbidden.get_or_insert_with(|| format.name.clone());
            } else {
                total += format.score;
                matched_formats.push(format.name.clone());
            }
        }
    }

    let tier = profile.tier(&features);
    if let Some((_, tier)) = tier {
        total += tier.score;
    }

    let rejected = profile
        .reject_reason(&features, release.size)
        .or_else(|| forbidden.map(|name| format!("forbidden format: {name}")));
    let reason = match &rejected {
        Some(reason) => reason.clone(),
        None => match tier.and_then(|(_, tier)| tier.name.clone()) {
            Some(name) => format!("accepted with score {total} ({name})"),
            None => format!("accepted with score {total}"),
        },
    };

    Score {
        total,
        matched_formats,
        rejected,
        reason,
    }
}

/// Score and sort releases.
///
/// Order is deterministic: accepted releases first, then score descending, then
/// size descending, then title ascending. Rejected releases sort last with the
/// same tie-break rules.
pub fn rank(profile: &QualityProfile, releases: &[Release]) -> Vec<(Release, Score)> {
    let mut scored: Vec<(Release, Score)> = releases
        .iter()
        .map(|release| (release.clone(), score(profile, release)))
        .collect();
    scored.sort_by(|(left_release, left), (right_release, right)| {
        left.rejected
            .is_some()
            .cmp(&right.rejected.is_some())
            .then_with(|| right.total.cmp(&left.total))
            .then_with(|| right_release.size.cmp(&left_release.size))
            .then_with(|| left_release.title.cmp(&right_release.title))
    });
    scored
}

/// Built-in profiles shipped inside the binary.
pub const BUILTIN_PROFILES: &[(&str, &str)] = &[
    ("hd-1080p", include_str!("profiles/hd-1080p.toml")),
    (
        "bilingual-1080p",
        include_str!("profiles/bilingual-1080p.toml"),
    ),
    ("fr-1080p", include_str!("profiles/fr-1080p.toml")),
    ("uhd-2160p", include_str!("profiles/uhd-2160p.toml")),
    ("anime", include_str!("profiles/anime.toml")),
];

/// Parse one built-in profile by name.
pub fn builtin_profile(name: &str) -> Result<QualityProfile, Error> {
    let (_, body) = BUILTIN_PROFILES
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .ok_or_else(|| Error::NotFound(format!("profile {name}")))?;
    QualityProfile::from_toml_str(body)
}

/// Parse every built-in profile, in declaration order.
pub fn builtin_profiles() -> Result<Vec<QualityProfile>, Error> {
    BUILTIN_PROFILES
        .iter()
        .map(|(_, body)| QualityProfile::from_toml_str(body))
        .collect()
}

/// One row of the `profiles` table.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct StoredProfile {
    pub name: String,
    pub body: String,
    pub updated_at: Option<String>,
}

/// Insert or update a profile body by name.
pub async fn save_profile(pool: &sqlx::SqlitePool, name: &str, body: &str) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO profiles (name, body, updated_at) \
         VALUES (?1, ?2, datetime('now')) \
         ON CONFLICT(name) DO UPDATE SET body = excluded.body, updated_at = datetime('now')",
    )
    .bind(name)
    .bind(body)
    .execute(pool)
    .await
    .map_err(db_error)?;
    Ok(())
}

/// Read one stored profile body.
pub async fn stored_profile_body(
    pool: &sqlx::SqlitePool,
    name: &str,
) -> Result<Option<String>, Error> {
    sqlx::query_scalar::<_, String>("SELECT body FROM profiles WHERE name = ?1")
        .bind(name)
        .fetch_optional(pool)
        .await
        .map_err(db_error)
}

/// Read every stored profile, ordered by name.
pub async fn stored_profiles(pool: &sqlx::SqlitePool) -> Result<Vec<StoredProfile>, Error> {
    sqlx::query_as::<_, StoredProfile>("SELECT name, body, updated_at FROM profiles ORDER BY name")
        .fetch_all(pool)
        .await
        .map_err(db_error)
}

/// Remove one stored profile. Returns whether a row existed.
pub async fn delete_profile(pool: &sqlx::SqlitePool, name: &str) -> Result<bool, Error> {
    let done = sqlx::query("DELETE FROM profiles WHERE name = ?1")
        .bind(name)
        .execute(pool)
        .await
        .map_err(db_error)?;
    Ok(done.rows_affected() > 0)
}

/// Store the built-in profiles. Returns the number of rows written.
pub async fn seed_builtin_profiles(pool: &sqlx::SqlitePool) -> Result<usize, Error> {
    let mut written = 0;
    for (name, body) in BUILTIN_PROFILES {
        QualityProfile::from_toml_str(body)?;
        save_profile(pool, name, body).await?;
        written += 1;
    }
    Ok(written)
}

fn db_error(err: sqlx::Error) -> Error {
    Error::Db(err.to_string())
}

/// Resolve a profile by name: the built-in set first, then a custom profile
/// saved from the UI.
pub async fn resolve_profile(pool: &sqlx::SqlitePool, name: &str) -> Result<QualityProfile, Error> {
    if let Ok(profile) = builtin_profile(name) {
        return Ok(profile);
    }
    // Older builds stored the display name ("HD 1080p") in a user's cap or a
    // request. Accept it so those rows keep working.
    if let Ok(profiles) = builtin_profiles()
        && let Some(profile) = profiles
            .into_iter()
            .find(|profile| profile.name.eq_ignore_ascii_case(name.trim()))
    {
        return Ok(profile);
    }
    let body = stored_profile_body(pool, name)
        .await?
        .ok_or_else(|| Error::NotFound(format!("profile {name}")))?;
    QualityProfile::from_toml_str(&body)
}

/// The highest resolution tier a profile allows. Used to rank profiles
/// against each other, e.g. for a per-user quality cap on requests.
pub async fn profile_tier(pool: &sqlx::SqlitePool, name: &str) -> Result<Quality, Error> {
    let profile = resolve_profile(pool, name).await?;
    Ok(profile
        .allowed
        .iter()
        .copied()
        .max()
        .unwrap_or(Quality::Unknown))
}

#[derive(Debug, Clone, Deserialize)]
struct ProfileDef {
    name: String,
    #[serde(default)]
    cutoff: Option<String>,
    #[serde(default)]
    upgrade_allowed: bool,
    #[serde(default)]
    allowed: Vec<String>,
    #[serde(default)]
    sizes: BTreeMap<String, SizeRangeDef>,
    #[serde(default)]
    languages: Vec<String>,
    #[serde(default)]
    language_strict: bool,
    #[serde(default)]
    required_audio: Vec<String>,
    #[serde(default)]
    language_tiers: Vec<LanguageTierDef>,
    #[serde(default)]
    custom_formats: Vec<CustomFormatDef>,
}

#[derive(Debug, Clone, Deserialize)]
struct LanguageTierDef {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    score: i32,
    #[serde(default)]
    audio: Vec<String>,
    #[serde(default)]
    subs: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct SizeRangeDef {
    #[serde(default)]
    min: Option<SizeInput>,
    #[serde(default)]
    max: Option<SizeInput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum SizeInput {
    Text(String),
    Int(u64),
}

impl SizeInput {
    fn bytes(&self) -> Option<u64> {
        match self {
            SizeInput::Text(text) => parse_size(text),
            SizeInput::Int(value) => Some(*value),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct CustomFormatDef {
    name: String,
    #[serde(default)]
    score: i32,
    #[serde(default)]
    forbidden: bool,
    #[serde(default)]
    regex: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    resolution: Option<String>,
    #[serde(default)]
    video_codec: Option<String>,
    #[serde(default)]
    audio_codec: Option<String>,
    #[serde(default)]
    channels: Option<String>,
    #[serde(default)]
    hdr: Option<String>,
    #[serde(default)]
    release_group: Option<String>,
    #[serde(default)]
    edition: Option<String>,
    #[serde(default)]
    language: Option<String>,
}

#[derive(Debug, Clone)]
struct Matcher {
    regex: Option<Regex>,
    source: Option<&'static str>,
    resolution: Option<Quality>,
    video_codec: Option<&'static str>,
    audio_codec: Option<&'static str>,
    channels: Option<&'static str>,
    hdr: Option<&'static str>,
    release_group: Option<String>,
    edition: Option<&'static str>,
    language: Option<&'static str>,
}

impl Matcher {
    fn build(def: &CustomFormatDef) -> Result<Self, Error> {
        let name = &def.name;
        if name.trim().is_empty() {
            return Err(Error::Other("custom format name is empty".to_string()));
        }

        let mut has_criteria = false;

        let regex =
            match &def.regex {
                Some(pattern) => {
                    has_criteria = true;
                    Some(Regex::new(pattern).map_err(|e| {
                        Error::Other(format!("custom format {name}: bad regex: {e}"))
                    })?)
                }
                None => None,
            };
        let source = match &def.source {
            Some(raw) => {
                has_criteria = true;
                Some(normalize_source(raw).ok_or_else(|| {
                    Error::Other(format!("custom format {name}: unknown source {raw}"))
                })?)
            }
            None => None,
        };
        let resolution = match &def.resolution {
            Some(raw) => {
                has_criteria = true;
                Some(Quality::parse(raw).ok_or_else(|| {
                    Error::Other(format!("custom format {name}: unknown resolution {raw}"))
                })?)
            }
            None => None,
        };
        let video_codec = match &def.video_codec {
            Some(raw) => {
                has_criteria = true;
                Some(normalize_video_codec(raw).ok_or_else(|| {
                    Error::Other(format!("custom format {name}: unknown video codec {raw}"))
                })?)
            }
            None => None,
        };
        let audio_codec = match &def.audio_codec {
            Some(raw) => {
                has_criteria = true;
                Some(normalize_audio_codec(raw).ok_or_else(|| {
                    Error::Other(format!("custom format {name}: unknown audio codec {raw}"))
                })?)
            }
            None => None,
        };
        let channels = match &def.channels {
            Some(raw) => {
                has_criteria = true;
                Some(normalize_channels(raw).ok_or_else(|| {
                    Error::Other(format!("custom format {name}: unknown channels {raw}"))
                })?)
            }
            None => None,
        };
        let hdr = match &def.hdr {
            Some(raw) => {
                has_criteria = true;
                Some(normalize_hdr(raw).ok_or_else(|| {
                    Error::Other(format!("custom format {name}: unknown hdr {raw}"))
                })?)
            }
            None => None,
        };
        let release_group = match &def.release_group {
            Some(raw) => {
                has_criteria = true;
                let group = raw.trim().to_ascii_lowercase();
                if group.is_empty() {
                    return Err(Error::Other(format!(
                        "custom format {name}: empty release group"
                    )));
                }
                Some(group)
            }
            None => None,
        };
        let edition = match &def.edition {
            Some(raw) => {
                has_criteria = true;
                Some(normalize_edition(raw).ok_or_else(|| {
                    Error::Other(format!("custom format {name}: unknown edition {raw}"))
                })?)
            }
            None => None,
        };
        let language = match &def.language {
            Some(raw) => {
                has_criteria = true;
                Some(normalize_language(raw).ok_or_else(|| {
                    Error::Other(format!("custom format {name}: unknown language {raw}"))
                })?)
            }
            None => None,
        };

        if !has_criteria {
            return Err(Error::Other(format!(
                "custom format {name} has no match criteria"
            )));
        }

        Ok(Self {
            regex,
            source,
            resolution,
            video_codec,
            audio_codec,
            channels,
            hdr,
            release_group,
            edition,
            language,
        })
    }

    fn matches(&self, features: &Features<'_>) -> bool {
        if let Some(regex) = &self.regex
            && !regex.is_match(features.title)
        {
            return false;
        }
        if let Some(want) = self.source
            && features.source != Some(want)
        {
            return false;
        }
        if let Some(want) = self.resolution
            && features.quality != want
        {
            return false;
        }
        if let Some(want) = self.video_codec
            && features.video_codec != Some(want)
        {
            return false;
        }
        if let Some(want) = self.audio_codec
            && features.audio_codec != Some(want)
        {
            return false;
        }
        if let Some(want) = self.channels
            && features.channels != Some(want)
        {
            return false;
        }
        if let Some(want) = self.hdr
            && !hdr_matches(want, features.hdr)
        {
            return false;
        }
        if let Some(want) = &self.release_group
            && features.release_group.as_deref() != Some(want.as_str())
        {
            return false;
        }
        if let Some(want) = self.edition
            && features.edition != Some(want)
        {
            return false;
        }
        if let Some(want) = self.language
            && !language_satisfies(want, &features.audio)
            && !language_satisfies(want, &features.subs)
        {
            return false;
        }
        true
    }
}

#[derive(Debug)]
struct Features<'a> {
    title: &'a str,
    quality: Quality,
    source: Option<&'static str>,
    video_codec: Option<&'static str>,
    audio_codec: Option<&'static str>,
    channels: Option<&'static str>,
    hdr: Option<&'static str>,
    release_group: Option<String>,
    edition: Option<&'static str>,
    /// Spoken languages the name advertises.
    audio: Vec<&'static str>,
    /// Subtitle languages the name advertises, from tags like `VOSTFR`.
    subs: Vec<&'static str>,
}

impl<'a> Features<'a> {
    fn extract(title: &'a str, quality_hint: Option<&str>) -> Self {
        let lower = title.to_ascii_lowercase();
        let quality = quality_hint
            .and_then(Quality::parse)
            .unwrap_or_else(|| Quality::detect(title));
        let (audio, subs) = detect_languages(&lower);
        Self {
            title,
            quality,
            source: detect_source(&lower),
            video_codec: detect_video_codec(&lower),
            audio_codec: detect_audio_codec(&lower),
            channels: detect_channels(&lower),
            hdr: detect_hdr(&lower),
            release_group: detect_release_group(title),
            edition: detect_edition(&lower),
            audio,
            subs,
        }
    }
}

fn hdr_matches(want: &str, have: Option<&str>) -> bool {
    let Some(have) = have else {
        return false;
    };
    want == have || (want == "hdr" && (have.starts_with("hdr") || have == "dv" || have == "hlg"))
}

fn tokens(text: &str) -> impl Iterator<Item = &str> + '_ {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
}

fn has_token(text: &str, want: &str) -> bool {
    tokens(text).any(|token| token == want)
}

fn detect_source(lower: &str) -> Option<&'static str> {
    if lower.contains("remux") {
        return Some("remux");
    }
    if lower.contains("blu-ray") || lower.contains("bluray") || lower.contains("bdrip") {
        return Some("bluray");
    }
    if lower.contains("web-dl") || lower.contains("webdl") {
        return Some("web-dl");
    }
    if lower.contains("webrip") || lower.contains("web-rip") {
        return Some("webrip");
    }
    if lower.contains("hdtv") {
        return Some("hdtv");
    }
    if lower.contains("dvdrip") || lower.contains("dvd") {
        return Some("dvd");
    }
    if lower.contains("hdrip") {
        return Some("hdrip");
    }
    if lower.contains("telesync") {
        return Some("ts");
    }
    if lower.contains("screener") {
        return Some("screener");
    }
    for token in tokens(lower) {
        match token {
            "cam" | "hdcam" => return Some("cam"),
            "ts" => return Some("ts"),
            "scr" | "screener" => return Some("screener"),
            _ => {}
        }
    }
    None
}

fn detect_video_codec(lower: &str) -> Option<&'static str> {
    if lower.contains("x265") || lower.contains("h265") || lower.contains("hevc") {
        Some("x265")
    } else if lower.contains("x264") || lower.contains("h264") || lower.contains("avc") {
        Some("x264")
    } else if lower.contains("av1") {
        Some("av1")
    } else if lower.contains("vp9") {
        Some("vp9")
    } else if lower.contains("xvid") {
        Some("xvid")
    } else {
        None
    }
}

fn detect_audio_codec(lower: &str) -> Option<&'static str> {
    if lower.contains("truehd") {
        Some("truehd")
    } else if lower.contains("dts-hd") || lower.contains("dtshd") {
        Some("dts-hd")
    } else if lower.contains("dts") {
        Some("dts")
    } else if lower.contains("eac3") || lower.contains("ddp") || lower.contains("dd+") {
        Some("eac3")
    } else if lower.contains("ac3") {
        Some("ac3")
    } else if lower.contains("aac") {
        Some("aac")
    } else if lower.contains("flac") {
        Some("flac")
    } else if lower.contains("opus") {
        Some("opus")
    } else if lower.contains("mp3") {
        Some("mp3")
    } else if lower.contains("pcm") {
        Some("pcm")
    } else {
        None
    }
}

fn detect_channels(lower: &str) -> Option<&'static str> {
    if lower.contains("7.1") {
        Some("7.1")
    } else if lower.contains("5.1") {
        Some("5.1")
    } else if lower.contains("2.0") {
        Some("2.0")
    } else if lower.contains("1.0") {
        Some("1.0")
    } else {
        None
    }
}

fn detect_hdr(lower: &str) -> Option<&'static str> {
    if (lower.contains("dolby") && lower.contains("vision"))
        || lower.contains("dovi")
        || has_token(lower, "dv")
    {
        Some("dv")
    } else if lower.contains("hdr10+") || lower.contains("hdr10plus") {
        Some("hdr10+")
    } else if lower.contains("hdr10") {
        Some("hdr10")
    } else if lower.contains("hlg") {
        Some("hlg")
    } else if lower.contains("hdr") {
        Some("hdr")
    } else {
        None
    }
}

fn detect_edition(lower: &str) -> Option<&'static str> {
    if lower.contains("director") {
        Some("director")
    } else if lower.contains("extended") {
        Some("extended")
    } else if lower.contains("unrated") {
        Some("unrated")
    } else if lower.contains("remaster") {
        Some("remastered")
    } else if lower.contains("imax") {
        Some("imax")
    } else if lower.contains("criterion") {
        Some("criterion")
    } else if lower.contains("theatrical") {
        Some("theatrical")
    } else if lower.contains("special") && lower.contains("edition") {
        Some("special")
    } else {
        None
    }
}

fn detect_release_group(title: &str) -> Option<String> {
    let (_, last) = title.rsplit_once('-')?;
    let group = last.trim();
    if group.is_empty() || group.len() > 40 || group.contains('.') {
        return None;
    }
    if !group
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    let lower = group.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "dl" | "ray"
            | "rip"
            | "hd"
            | "uhd"
            | "web"
            | "x264"
            | "x265"
            | "h264"
            | "h265"
            | "hevc"
            | "av1"
    ) {
        return None;
    }
    Some(lower)
}

/// Split the languages a release name advertises into audio tracks and
/// subtitle tracks. `VOSTFR` and `SUBFRENCH` mean French subtitles over the
/// original audio, so they must not count as French audio.
fn detect_languages(lower: &str) -> (Vec<&'static str>, Vec<&'static str>) {
    let mut audio = Vec::new();
    let mut subs = Vec::new();
    // The tokenizer splits `es-419` into `es` and `419`, so region tags need a
    // substring check. A bare `spa`/`spanish` tag cannot tell Latin America
    // from Spain, so it keeps the generic `es` code.
    for (tag, code) in [
        ("es-419", "es-419"),
        ("es-005", "es-419"),
        ("es-es", "es-ES"),
    ] {
        if lower.contains(tag) && !audio.contains(&code) {
            audio.push(code);
        }
    }
    for token in tokens(lower) {
        if matches!(token, "vostfr" | "vost" | "subfrench" | "subfr" | "subf") {
            if !subs.contains(&"fr") {
                subs.push("fr");
            }
            continue;
        }
        let language = match token {
            "multi" | "dual" => "multi",
            "eng" | "english" => "en",
            "ita" | "italian" => "it",
            "jpn" | "japanese" | "jap" => "ja",
            "fre" | "fra" | "french" | "truefrench" | "vf" | "vff" | "vfq" => "fr",
            "ger" | "deu" | "german" => "de",
            "spa" | "spanish" => "es",
            "lat" | "latino" | "latam" => "es-419",
            "cast" | "castellano" => "es-ES",
            "rus" | "russian" => "ru",
            "kor" | "korean" => "ko",
            "chi" | "zho" | "chinese" => "zh",
            "por" | "portuguese" => "pt",
            _ => continue,
        };
        if !audio.contains(&language) {
            audio.push(language);
        }
    }
    (audio, subs)
}

fn normalize_source(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "remux" => Some("remux"),
        "bluray" | "blu-ray" | "bdrip" | "bd" => Some("bluray"),
        "web-dl" | "webdl" | "web" => Some("web-dl"),
        "webrip" | "web-rip" => Some("webrip"),
        "hdtv" => Some("hdtv"),
        "dvd" | "dvdrip" => Some("dvd"),
        "hdrip" => Some("hdrip"),
        "ts" | "telesync" => Some("ts"),
        "cam" | "hdcam" => Some("cam"),
        "scr" | "screener" => Some("screener"),
        _ => None,
    }
}

fn normalize_video_codec(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "x265" | "h265" | "hevc" => Some("x265"),
        "x264" | "h264" | "avc" => Some("x264"),
        "av1" => Some("av1"),
        "vp9" => Some("vp9"),
        "xvid" => Some("xvid"),
        _ => None,
    }
}

fn normalize_audio_codec(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "truehd" => Some("truehd"),
        "dts-hd" | "dtshd" | "dts-hd ma" | "dts-hd.ma" => Some("dts-hd"),
        "dts" => Some("dts"),
        "eac3" | "ddp" | "dd+" => Some("eac3"),
        "ac3" | "dd" => Some("ac3"),
        "aac" => Some("aac"),
        "flac" => Some("flac"),
        "opus" => Some("opus"),
        "mp3" => Some("mp3"),
        "pcm" => Some("pcm"),
        _ => None,
    }
}

fn normalize_channels(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "7.1" | "8ch" => Some("7.1"),
        "5.1" | "6ch" => Some("5.1"),
        "2.0" | "2ch" | "stereo" => Some("2.0"),
        "1.0" | "mono" => Some("1.0"),
        _ => None,
    }
}

fn normalize_hdr(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "dv" | "dolby vision" | "dolby-vision" | "dovi" => Some("dv"),
        "hdr10+" | "hdr10plus" | "hdr10 plus" => Some("hdr10+"),
        "hdr10" => Some("hdr10"),
        "hdr" => Some("hdr"),
        "hlg" => Some("hlg"),
        _ => None,
    }
}

fn normalize_edition(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "director" | "directors" | "director's cut" | "directors cut" | "dc" => Some("director"),
        "extended" => Some("extended"),
        "unrated" => Some("unrated"),
        "remastered" | "remaster" => Some("remastered"),
        "imax" => Some("imax"),
        "criterion" => Some("criterion"),
        "theatrical" => Some("theatrical"),
        "special" | "special edition" => Some("special"),
        _ => None,
    }
}

use crate::domain::languages::normalize as normalize_language;
pub use crate::domain::languages::{canonical_language, language_satisfies, missing_languages};
