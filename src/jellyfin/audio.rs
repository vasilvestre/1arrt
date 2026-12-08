//! Audio track reporting for the Jellyfin adapter: one `MediaStream` per real
//! audio track, with the default index taken from the user's preferred
//! language.

use super::{JellyfinState, audio_codec_of, sessions};
use axum::http::HeaderMap;
use serde_json::json;

/// The audio language the calling user picked in their player settings, or
/// empty when they never chose one. Falls back to the `default` row because
/// the built-in UI saves its setting under that user id.
pub(super) async fn preferred_audio_language(state: &JellyfinState, headers: &HeaderMap) -> String {
    preference(state, headers, "audio_language").await
}

/// The language the calling user wants library titles in, or empty.
pub(super) async fn display_language(state: &JellyfinState, headers: &HeaderMap) -> String {
    preference(state, headers, "metadata_language").await
}

async fn preference(state: &JellyfinState, headers: &HeaderMap, column: &str) -> String {
    let Some(pool) = &state.pool else {
        return String::new();
    };
    let user = sessions::user_id_for_token(state, &sessions::auth_token(headers));
    let mut owners = vec!["default".to_string()];
    if !user.is_empty() {
        owners.insert(0, user);
    }
    for owner in owners {
        let found: Option<(String, String)> = sqlx::query_as(
            "SELECT audio_language, metadata_language FROM user_player_settings WHERE user_id = ?",
        )
        .bind(owner)
        .fetch_optional(pool)
        .await
        .unwrap_or(None);
        let language = found.map(|(audio, metadata)| match column {
            "audio_language" => audio,
            _ => metadata,
        });
        if let Some(language) = language.filter(|l| !l.trim().is_empty()) {
            return language;
        }
    }
    String::new()
}

pub(super) fn iso639_2(code: &str) -> &'static str {
    match code {
        "en" => "eng",
        "es" | "es-419" | "es-ES" => "spa",
        "fr" => "fre",
        "de" => "ger",
        "it" => "ita",
        "ja" => "jpn",
        "ko" => "kor",
        "pt" => "por",
        "ru" => "rus",
        "zh" => "chi",
        "multi" => "mul",
        _ => "und",
    }
}

/// Jellyfin audio streams for the tracks the file really has, plus the index
/// to play by default. That index follows the user's preferred language, then
/// the file's own default track, then the first track.
///
/// Clients poll `MediaSources` and `PlaybackInfo` often, so the probe result is
/// cached per path and thrown away when the file's mtime or size changes.
pub(super) fn audio_streams(path: &str, preferred: &str) -> (Vec<serde_json::Value>, u32) {
    let Some(probed) = probed_audio(path) else {
        return (
            vec![audio_stream_json(1, audio_codec_of(path), "und", 0)],
            1,
        );
    };
    let chosen = choose_audio(&probed.languages, &probed.defaults, preferred) as u32;
    let mut streams = probed.streams;
    if let Some(default) = streams.get_mut(chosen as usize - 1) {
        default["IsDefault"] = json!(true);
    }
    (streams, chosen)
}

/// Probe-derived audio tracks of one file. The JSON streams carry
/// `IsDefault: false`, so a repeat request only flips the chosen one.
#[derive(Clone)]
struct ProbedAudio {
    fingerprint: (u64, u64),
    streams: Vec<serde_json::Value>,
    languages: Vec<Option<&'static str>>,
    defaults: Vec<bool>,
}

/// Keep the cache smaller than a whole library; a clear is cheaper than tracking use.
const PROBE_CACHE_LIMIT: usize = 512;

fn probe_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, ProbedAudio>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, ProbedAudio>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn fingerprint(path: &str) -> (u64, u64) {
    std::fs::metadata(path)
        .ok()
        .and_then(|metadata| {
            let modified = metadata.modified().ok()?;
            let seconds = modified
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_secs();
            Some((seconds, metadata.len()))
        })
        .unwrap_or((0, 0))
}

fn probed_audio(path: &str) -> Option<ProbedAudio> {
    let print = fingerprint(path);
    if let Ok(cache) = probe_cache().lock()
        && let Some(cached) = cache.get(path)
        && cached.fingerprint == print
    {
        return Some(cached.clone());
    }
    let probed = probe(path, print)?;
    if let Ok(mut cache) = probe_cache().lock() {
        if cache.len() >= PROBE_CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(path.to_string(), probed.clone());
    }
    Some(probed)
}

fn probe(path: &str, fingerprint: (u64, u64)) -> Option<ProbedAudio> {
    let (tracks, _) = crate::media::ffprobe::tracks(path).ok()?;
    if tracks.is_empty() {
        return None;
    }
    let languages: Vec<Option<&'static str>> = tracks
        .iter()
        .map(|track| {
            track
                .language
                .as_deref()
                .and_then(crate::domain::languages::canonical_language)
        })
        .collect();
    let defaults: Vec<bool> = tracks.iter().map(|track| track.default).collect();
    let streams = tracks
        .iter()
        .enumerate()
        .map(|(position, track)| {
            audio_stream_json(
                position as u32 + 1,
                &track.codec,
                iso639_2(languages[position].unwrap_or("und")),
                track.channels.unwrap_or(0),
            )
        })
        .collect();
    Some(ProbedAudio {
        fingerprint,
        streams,
        languages,
        defaults,
    })
}

/// 1-based index of the audio track to play. Preferences win, then the file's
/// own default flag, then the first track.
fn choose_audio(languages: &[Option<&str>], defaults: &[bool], preferred: &str) -> usize {
    let preferred = preferred.trim();
    if !preferred.is_empty()
        && let Some(position) = languages.iter().position(|language| {
            language.is_some_and(|code| {
                crate::domain::languages::language_satisfies(preferred, &[code])
            })
        })
    {
        return position + 1;
    }
    defaults.iter().position(|flag| *flag).unwrap_or(0) + 1
}

fn audio_stream_json(index: u32, codec: &str, language: &str, channels: u32) -> serde_json::Value {
    json!({
        "Index": index,
        "Type": "Audio",
        "Codec": codec,
        "Language": language,
        "Channels": channels,
        "IsDefault": false,
    })
}

#[cfg(test)]
mod audio_tests {
    use super::*;

    #[test]
    fn default_audio_follows_preference_then_file_default() {
        let languages = [Some("en"), Some("es-419")];
        let defaults = [true, false];
        assert_eq!(choose_audio(&languages, &defaults, "es-419"), 2);
        assert_eq!(choose_audio(&languages, &defaults, "es"), 2);
        assert_eq!(choose_audio(&languages, &defaults, "fr"), 1);
        assert_eq!(choose_audio(&languages, &defaults, "es-ES"), 1);
        let untagged = [None, None];
        assert_eq!(choose_audio(&untagged, &[false, true], ""), 2);
    }

    #[test]
    fn language_codes_map_to_iso639_2() {
        assert_eq!(iso639_2("es-419"), "spa");
        assert_eq!(iso639_2("en"), "eng");
        assert_eq!(iso639_2("unknown"), "und");
    }
}
