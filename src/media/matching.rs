//! Filename parsing and candidate scoring for metadata matching.

use std::cmp::Ordering;
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::media::metadata::{ExternalIds, SearchCandidate};

/// At or above this confidence the provider match is applied automatically.
pub const AUTO_MATCH_THRESHOLD: f32 = 0.9;
/// Between this value and [`AUTO_MATCH_THRESHOLD`] a human must confirm.
pub const CONFIRMATION_THRESHOLD: f32 = 0.6;

/// Everything needed to match one local item against provider search results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchQuery {
    /// Original filename or title.
    pub raw: String,
    /// Normalized title used for scoring.
    pub title: String,
    pub year: Option<i32>,
    pub ids: ExternalIds,
}

impl MatchQuery {
    /// Parse a filename or title into a normalized query.
    ///
    /// Embedded ids such as `{tmdb-603}`, `[imdb-tt0133093]` and
    /// `[tmdbid-603]` are extracted before the title is normalized.
    pub fn parse(input: &str) -> Self {
        let source = title_source(input);
        let ids = parse_embedded_ids(source);
        let year = extract_year(source).or_else(|| extract_year(input));
        let title = normalize_title(source);
        let title = if title.is_empty() {
            normalize_title(input)
        } else {
            title
        };
        Self {
            raw: input.to_string(),
            title,
            year,
            ids,
        }
    }
}

/// A scored candidate.
#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    pub confidence: f32,
    pub candidate: SearchCandidate,
}

impl Match {
    pub fn class(&self) -> MatchClass {
        classify(self.confidence)
    }
}

/// A match that requires human confirmation, with other plausible candidates.
#[derive(Debug, Clone, PartialEq)]
pub struct NeedsConfirmation {
    pub query: MatchQuery,
    pub best: Match,
    pub alternatives: Vec<Match>,
}

/// In-memory list of items waiting for a confirmation decision.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NeedsConfirmationList {
    pub items: Vec<NeedsConfirmation>,
}

impl NeedsConfirmationList {
    pub fn push(&mut self, item: NeedsConfirmation) {
        self.items.push(item);
    }

    pub fn iter(&self) -> impl Iterator<Item = &NeedsConfirmation> {
        self.items.iter()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Result of matching one query against all candidates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MatchOutcome {
    pub auto: Vec<Match>,
    pub needs_confirmation: NeedsConfirmationList,
    pub unmatched: Vec<MatchQuery>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchClass {
    Auto,
    NeedsConfirmation,
    NoMatch,
}

pub fn classify(confidence: f32) -> MatchClass {
    if confidence >= AUTO_MATCH_THRESHOLD {
        MatchClass::Auto
    } else if confidence >= CONFIRMATION_THRESHOLD {
        MatchClass::NeedsConfirmation
    } else {
        MatchClass::NoMatch
    }
}

/// Score one candidate against one query.
///
/// An embedded id wins outright because the filename states the provider id.
/// Otherwise the score is 0.9 times the normalized token overlap, plus 0.1 for
/// an equal year, or minus 0.15 when both years are known and differ. The base
/// weight alone can reach the auto-match threshold: a series episode's query
/// usually carries no year at all (it names the show, not a release date), and
/// that must not by itself make an otherwise exact title match ambiguous.
pub fn score(query: &MatchQuery, candidate: &SearchCandidate) -> f32 {
    if query.ids.tmdb.is_some() && query.ids.tmdb == candidate.ids.tmdb {
        return 1.0;
    }
    if let (Some(left), Some(right)) = (query.ids.imdb.as_deref(), candidate.ids.imdb.as_deref())
        && left.eq_ignore_ascii_case(right)
    {
        return 0.99;
    }
    if query.ids.tvdb.is_some() && query.ids.tvdb == candidate.ids.tvdb {
        return 0.98;
    }

    let query_title = normalize_title(&query.title);
    let candidate_title = normalize_title(&candidate.title);
    let similarity = token_similarity(&query_title, &candidate_title);
    if similarity == 0.0 {
        return 0.0;
    }

    let mut confidence = 0.9 * similarity;
    match (query.year, candidate.year) {
        (Some(left), Some(right)) if left == right => confidence += 0.1,
        (Some(_), Some(_)) => confidence -= 0.15,
        _ => {}
    }
    confidence.clamp(0.0, 1.0)
}

/// Highest-scoring candidate, even when the score is too low to use.
pub fn best_match(query: &MatchQuery, candidates: &[SearchCandidate]) -> Option<Match> {
    candidates
        .iter()
        .map(|candidate| Match {
            confidence: score(query, candidate),
            candidate: candidate.clone(),
        })
        .max_by(|left, right| {
            left.confidence
                .partial_cmp(&right.confidence)
                .unwrap_or(Ordering::Equal)
        })
}

/// Match one query and sort the result into auto, confirmation or no match.
pub fn evaluate(query: MatchQuery, candidates: &[SearchCandidate]) -> MatchOutcome {
    let mut ranked: Vec<Match> = candidates
        .iter()
        .map(|candidate| Match {
            confidence: score(&query, candidate),
            candidate: candidate.clone(),
        })
        .collect();
    ranked.sort_by(|left, right| {
        right
            .confidence
            .partial_cmp(&left.confidence)
            .unwrap_or(Ordering::Equal)
    });

    let mut outcome = MatchOutcome::default();
    let Some(best) = ranked.first().cloned() else {
        outcome.unmatched.push(query);
        return outcome;
    };

    match classify(best.confidence) {
        MatchClass::Auto => outcome.auto.push(best),
        MatchClass::NeedsConfirmation => {
            let alternatives = ranked
                .into_iter()
                .skip(1)
                .filter(|candidate| candidate.confidence >= CONFIRMATION_THRESHOLD)
                .take(5)
                .collect();
            outcome.needs_confirmation.push(NeedsConfirmation {
                query,
                best,
                alternatives,
            });
        }
        MatchClass::NoMatch => outcome.unmatched.push(query),
    }
    outcome
}

/// A readable guess at a release's real title, for display before (or in place of) a
/// provider match: [`normalize_title`]'s cleaned words, title-cased.
///
/// This is a heuristic, not a match: it only removes known noise, so a token it does not
/// recognize (an episode marker, an uncommon tag) still shows up verbatim.
pub fn guess_display_title(input: &str) -> String {
    normalize_title(input)
        .split(' ')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lowercase the title and drop everything from the first release-metadata
/// token onward (year, season/episode marker, quality, codec, language...).
///
/// Release names put the real title first and metadata after it, but what
/// comes after that boundary is an open-ended grab bag — a quoted episode
/// title, an uploader credit, a release group — that no fixed token list can
/// fully enumerate. So instead of only removing tokens it recognizes as
/// noise and keeping everything else, this stops at the first one: there is
/// nothing on the far side of a quality tag or a `SxxEyy` marker that is
/// ever part of the title.
pub fn normalize_title(input: &str) -> String {
    let source = title_source(input);
    let without_groups = strip_bracketed(source);

    let mut tokens: Vec<String> = Vec::new();
    let mut skip_id_digits = false;
    for raw in without_groups.split(|character: char| !character.is_alphanumeric()) {
        if raw.is_empty() {
            continue;
        }
        let token = raw.to_ascii_lowercase();
        if is_id_label(&token) {
            skip_id_digits = true;
            continue;
        }
        if token.len() > 2
            && token.starts_with("tt")
            && token[2..]
                .chars()
                .all(|character| character.is_ascii_digit())
        {
            continue;
        }
        if skip_id_digits && token.chars().all(|character| character.is_ascii_digit()) {
            skip_id_digits = false;
            continue;
        }
        skip_id_digits = false;
        if is_boundary_token(&token) {
            break;
        }
        tokens.push(token);
    }
    tokens.join(" ")
}

/// Marks where the title ends and release metadata begins.
fn is_boundary_token(token: &str) -> bool {
    is_noise_token(token)
        || is_year_token(token)
        || is_season_token(token)
        || is_episode_tag_token(token)
}

/// A glued `SxxEyy` (or multi-episode `SxxEyyEzz`) marker, with no separator
/// between the season and episode digits for [`is_season_token`] to catch.
fn is_episode_tag_token(token: &str) -> bool {
    let Some(rest) = token.strip_prefix('s') else {
        return false;
    };
    let mut parts = rest.split('e');
    let season = parts.next().unwrap_or_default();
    if season.is_empty() || !season.chars().all(|character| character.is_ascii_digit()) {
        return false;
    }
    let episodes: Vec<&str> = parts.collect();
    !episodes.is_empty()
        && episodes
            .iter()
            .all(|episode| !episode.is_empty() && episode.chars().all(|c| c.is_ascii_digit()))
}

/// Extract `tmdb`, `imdb` and `tvdb` ids from a filename.
///
/// Accepted shapes include `{tmdb-603}`, `[tmdbid-603]`, `{imdb-tt0133093}`
/// and `[imdbid-tt0133093]`.
pub fn parse_embedded_ids(input: &str) -> ExternalIds {
    let mut ids = ExternalIds::default();
    let mut token = String::new();
    for character in input.chars() {
        if character.is_alphanumeric() || character == '-' {
            token.push(character.to_ascii_lowercase());
        } else {
            parse_id_token(&token, &mut ids);
            token.clear();
        }
    }
    parse_id_token(&token, &mut ids);
    ids
}

fn parse_id_token(token: &str, ids: &mut ExternalIds) {
    let Some((label, value)) = token.split_once('-') else {
        return;
    };
    match label {
        "tmdb" | "tmdbid" => ids.tmdb = value.parse().ok(),
        "tvdb" | "tvdbid" => ids.tvdb = value.parse().ok(),
        "imdb" | "imdbid" => {
            let digits = value.strip_prefix("tt").unwrap_or_default();
            if !digits.is_empty() && digits.chars().all(|character| character.is_ascii_digit()) {
                ids.imdb = Some(value.to_string());
            }
        }
        _ => {}
    }
}

fn is_id_label(token: &str) -> bool {
    matches!(
        token,
        "tmdb" | "tmdbid" | "imdb" | "imdbid" | "tvdb" | "tvdbid"
    )
}

fn title_source(input: &str) -> &str {
    let name = input.rsplit(['/', '\\']).next().unwrap_or(input);
    let lower = name.to_ascii_lowercase();
    for extension in [
        ".mkv", ".mp4", ".avi", ".mov", ".m4v", ".ts", ".wmv", ".flv", ".webm", ".mpg", ".mpeg",
    ] {
        if lower.ends_with(extension) {
            return &name[..name.len() - extension.len()];
        }
    }
    name
}

fn strip_bracketed(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut depth = 0usize;
    for character in input.chars() {
        match character {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => output.push(character),
            _ => {}
        }
    }
    output
}

/// A bare season marker (`s01`, `s1`, `s23`): noise on its own, outside an
/// `SxxEyy` pair already consumed elsewhere, usually left over from a season
/// or release-group folder name like `From.S01.MULTi...-TFA`.
fn is_season_token(token: &str) -> bool {
    token.len() >= 2
        && token.len() <= 3
        && token.starts_with('s')
        && token[1..]
            .chars()
            .all(|character| character.is_ascii_digit())
}

fn extract_year(input: &str) -> Option<i32> {
    for group in bracketed_groups(input) {
        if let Some(year) = year_in_text(group) {
            return Some(year);
        }
    }
    year_in_text(input)
}

fn bracketed_groups(input: &str) -> Vec<&str> {
    let mut groups = Vec::new();
    let mut open: Option<(char, usize)> = None;
    for (index, character) in input.char_indices() {
        match character {
            '(' | '[' | '{' => {
                if open.is_none() {
                    open = Some((character, index));
                }
            }
            ')' | ']' | '}' => {
                if let Some((opening, start)) = open
                    && closes(opening, character)
                {
                    groups.push(&input[start + opening.len_utf8()..index]);
                    open = None;
                }
            }
            _ => {}
        }
    }
    groups
}

fn closes(opening: char, closing: char) -> bool {
    matches!((opening, closing), ('(', ')') | ('[', ']') | ('{', '}'))
}

fn year_in_text(input: &str) -> Option<i32> {
    let bytes = input.as_bytes();
    let mut index = 0;
    while index + 4 <= bytes.len() {
        if bytes[index..index + 4]
            .iter()
            .all(|byte| byte.is_ascii_digit())
        {
            let end = index + 4;
            let previous_is_digit = index > 0 && bytes[index - 1].is_ascii_digit();
            let next_is_digit = end < bytes.len() && bytes[end].is_ascii_digit();
            let next_is_resolution = input[end..]
                .chars()
                .next()
                .is_some_and(|character| character == 'p' || character == 'P');
            if !previous_is_digit && !next_is_digit && !next_is_resolution {
                let year: i32 = input[index..end].parse().ok()?;
                if (1900..=2100).contains(&year) {
                    return Some(year);
                }
            }
            index = end;
        } else {
            index += 1;
        }
    }
    None
}

fn is_year_token(token: &str) -> bool {
    token
        .parse::<i32>()
        .is_ok_and(|year| (1900..=2100).contains(&year))
}

fn is_noise_token(token: &str) -> bool {
    matches!(
        token,
        "4k" | "8k"
            | "2160p"
            | "1440p"
            | "1080p"
            | "720p"
            | "576p"
            | "540p"
            | "480p"
            | "bluray"
            | "blu"
            | "ray"
            | "brrip"
            | "bdrip"
            | "dvdrip"
            | "hdrip"
            | "webrip"
            | "web"
            | "webdl"
            | "dl"
            | "hdtv"
            | "remux"
            | "hdcam"
            | "cam"
            | "ts"
            | "x264"
            | "x265"
            | "h264"
            | "h265"
            | "hevc"
            | "avc"
            | "av1"
            | "xvid"
            | "aac"
            | "ac3"
            | "eac3"
            | "dts"
            | "truehd"
            | "atmos"
            | "flac"
            | "mp3"
            | "dd"
            | "ddp"
            | "dd2"
            | "dd5"
            | "dd6"
            | "dd7"
            | "ddp2"
            | "ddp5"
            | "ddp6"
            | "ddp7"
            | "hdma"
            | "ma"
            | "proper"
            | "repack"
            | "final"
            | "extended"
            | "uncut"
            | "unrated"
            | "remastered"
            | "imax"
            | "uhd"
            | "hdr"
            | "hdr10"
            | "dv"
            | "dovi"
            | "dolby"
            | "vision"
            | "subs"
            | "sub"
            | "subfrench"
            | "truefrench"
            | "vostfr"
            | "vost"
            | "vff"
            | "vfq"
            | "vfi"
            | "vf2"
            | "hdlight"
            | "4klight"
            | "10bit"
            | "8bit"
            | "multi"
            | "dual"
            | "audio"
            | "eng"
            | "ita"
            | "fra"
            | "ger"
            | "spa"
            | "complete"
            | "internal"
            | "limited"
            | "theatrical"
            | "hd"
            | "light"
    ) || is_channel_count_token(token)
}

/// A bare speaker-channel count (`2ch`, `6ch`, `8ch`): a quality tag, not title text.
fn is_channel_count_token(token: &str) -> bool {
    token.len() >= 3
        && token.ends_with("ch")
        && token[..token.len() - 2]
            .chars()
            .all(|character| character.is_ascii_digit())
}

fn token_similarity(left: &str, right: &str) -> f32 {
    let left_tokens: HashSet<&str> = left.split_whitespace().collect();
    let right_tokens: HashSet<&str> = right.split_whitespace().collect();
    if left_tokens.is_empty() && right_tokens.is_empty() {
        return 1.0;
    }
    if left_tokens.is_empty() || right_tokens.is_empty() {
        return 0.0;
    }
    let intersection = left_tokens.intersection(&right_tokens).count() as f32;
    let union = left_tokens.union(&right_tokens).count() as f32;
    intersection / union
}
