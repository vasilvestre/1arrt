//! Language vocabulary shared by the arr pipeline (release titles, profile
//! requirements) and the media server (real audio tracks). Kept free of
//! feature gates so both sides read the same codes.

/// Map a raw tag to a canonical code: release-name words (`eng`, `latino`),
/// profile config and ffprobe tags (`es-MX`).
pub fn normalize(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "multi" | "multiple" => Some("multi"),
        "en" | "eng" | "english" => Some("en"),
        "it" | "ita" | "italian" => Some("it"),
        "ja" | "jpn" | "japanese" | "jap" => Some("ja"),
        "fr" | "fre" | "fra" | "french" => Some("fr"),
        "de" | "ger" | "deu" | "german" => Some("de"),
        "es" | "spa" | "spanish" => Some("es"),
        "es-419" | "es-005" | "es-la" | "lat" | "latino" | "latam" => Some("es-419"),
        "es-es" | "cast" | "castellano" => Some("es-ES"),
        "ru" | "rus" | "russian" => Some("ru"),
        "ko" | "kor" | "korean" => Some("ko"),
        "zh" | "chi" | "zho" | "chinese" => Some("zh"),
        "pt" | "por" | "portuguese" => Some("pt"),
        _ => None,
    }
}

/// Map a raw language tag to a canonical code. Handles the tags ffprobe
/// reports, including regional Spanish: `es-MX`, `es-AR` and `es-005` all mean
/// Latin American Spanish, `es-ES` means Castilian.
pub fn canonical_language(raw: &str) -> Option<&'static str> {
    let lower = raw.trim().to_ascii_lowercase();
    if let Some(code) = normalize(&lower) {
        return Some(code);
    }
    let base = lower.split(['-', '_']).next().unwrap_or_default();
    if base == "es" {
        return Some(if lower.contains('-') { "es-419" } else { "es" });
    }
    normalize(base)
}

/// Whether a list of language tags satisfies one wanted language. `multi`
/// counts as any language, the way the *arrs read a MULTi release. A generic
/// `es` tag satisfies both Spanish variants; an explicit `es-ES` does not
/// satisfy `es-419`, and the reverse.
pub fn language_satisfies<S: AsRef<str>>(want: &str, have: &[S]) -> bool {
    let want = want.trim().to_ascii_lowercase();
    have.iter().any(|have| {
        let have = have.as_ref().trim().to_ascii_lowercase();
        have == "multi" || have == want || spanish_tags_compatible(&want, &have)
    })
}

fn spanish_tags_compatible(want: &str, have: &str) -> bool {
    let spanish = ["es", "es-419", "es-ES"];
    spanish.contains(&want)
        && spanish.contains(&have)
        && (want == "es" || have == "es" || want == have)
}

/// Required languages that no tag in `have` satisfies.
pub fn missing_languages<S: AsRef<str>>(required: &[String], have: &[S]) -> Vec<String> {
    required
        .iter()
        .filter(|want| !language_satisfies(want, have))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spanish_variants_stay_distinct() {
        assert_eq!(canonical_language("spa"), Some("es"));
        assert_eq!(canonical_language("es-MX"), Some("es-419"));
        assert_eq!(canonical_language("es-ES"), Some("es-ES"));
        assert!(language_satisfies("es-419", &["es"]));
        assert!(!language_satisfies("es-419", &["es-ES"]));
        assert!(language_satisfies("en", &["multi"]));
    }
}

/// Language code TMDB accepts: an ISO 639-1 code with an optional region
/// (`fr`, `fr-CA`, `es-MX`). TMDB silently answers in English for anything
/// else, so an internal code such as `es-419` is mapped to `es-MX` first.
pub fn tmdb_language(raw: &str) -> Option<String> {
    let lower = raw.trim().replace('_', "-").to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let (base, region) = match lower.split_once('-') {
        Some((base, region)) => (base, region),
        None => (lower.as_str(), ""),
    };
    if base.len() != 2 || !base.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    // Internal Latin American Spanish code, not a TMDB region.
    let region = match (base, region) {
        ("es", "419" | "005" | "la") => "mx",
        (_, region) => region,
    };
    let region = if region.len() == 2 && region.chars().all(|c| c.is_ascii_alphabetic()) {
        Some(region.to_ascii_uppercase())
    } else {
        None
    };
    Some(match region {
        Some(region) => format!("{base}-{region}"),
        None => base.to_string(),
    })
}

/// What a library shows for an item in one language: the title stored in
/// `metadata_json` for that language, when the provider supplied one.
pub fn localized_title(metadata_json: &str, language: &str) -> Option<String> {
    let language = language.trim();
    if language.is_empty() {
        return None;
    }
    let meta: serde_json::Value = serde_json::from_str(metadata_json).ok()?;
    let translations = meta.get("translations")?;
    let code = canonical_language(language).unwrap_or(language);
    let mut candidates = vec![code.to_string()];
    if let Some((base, _)) = code.split_once('-') {
        candidates.push(base.to_string());
    }
    candidates.into_iter().find_map(|code| {
        translations
            .get(&code)?
            .get("title")?
            .as_str()
            .map(str::to_string)
            .filter(|title| !title.trim().is_empty())
    })
}

#[cfg(test)]
mod localized_title_tests {
    use super::{localized_title, tmdb_language};

    const META: &str =
        r#"{"translations":{"es-419":{"title":"La cosa"},"es":{"title":"La cosa (ES)"}}}"#;

    #[test]
    fn a_regional_code_falls_back_to_its_base_language() {
        assert_eq!(
            localized_title(META, "es-MX").as_deref(),
            Some("La cosa"),
            "es-MX canonicalizes to es-419"
        );
        assert_eq!(
            localized_title(META, "es-ES").as_deref(),
            Some("La cosa (ES)")
        );
    }

    #[test]
    fn tmdb_accepts_a_base_code_or_a_two_letter_region() {
        assert_eq!(tmdb_language("fr").as_deref(), Some("fr"));
        assert_eq!(tmdb_language("FR-BE").as_deref(), Some("fr-BE"));
        assert_eq!(tmdb_language("es_419").as_deref(), Some("es-MX"));
        assert_eq!(tmdb_language("en").as_deref(), Some("en"));
        assert_eq!(tmdb_language("  ").as_deref(), None);
        assert_eq!(tmdb_language("zz").as_deref(), Some("zz"));
        assert_eq!(tmdb_language("english").as_deref(), None);
    }

    #[test]
    fn a_missing_language_or_blank_title_returns_none() {
        assert_eq!(localized_title(META, "fr"), None);
        assert_eq!(localized_title("{}", "es"), None);
        assert_eq!(
            localized_title(r#"{"translations":{"es":{"title":"  "}}}"#, "es"),
            None
        );
    }
}
