//! Secret redaction shared by the debug/config endpoints and the in-memory
//! log buffer (see [`crate::logs`]).
//!
//! House rule (AGENTS.md): any debug or config output must redact secrets.
//! This module is the one place that decides what "looks like a secret", so
//! every caller stays consistent instead of growing its own regex.

use std::sync::LazyLock;

/// Query-string parameter and field names that hold a secret, matched
/// case-insensitively.
pub const SECRET_KEYS: [&str; 8] = [
    "apikey", "api_key", "passkey", "token", "key", "password", "passwd", "secret",
];

/// Redacts credentials embedded in a URL: query parameters named in
/// [`SECRET_KEYS`], and HTTP basic-auth userinfo (`user:pass@host`).
///
/// Indexers and download clients put their API key or passkey in the query
/// string, so this is the shape most grab/indexer URLs need redacted.
pub fn redact_url(url: &str) -> String {
    let Ok(mut parsed) = reqwest::Url::parse(url) else {
        return "<unparsable url>".to_string();
    };
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(k, v)| {
            let secret = SECRET_KEYS.contains(&k.to_ascii_lowercase().as_str());
            (
                k.into_owned(),
                if secret {
                    "REDACTED".into()
                } else {
                    v.into_owned()
                },
            )
        })
        .collect();
    if !pairs.is_empty() {
        parsed.query_pairs_mut().clear().extend_pairs(pairs);
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        let _ = parsed.set_username("REDACTED");
        let _ = parsed.set_password(None);
    }
    parsed.into()
}

/// `Authorization: Bearer <token>` or a bare `bearer <token>` anywhere in text.
static BEARER: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i)\bbearer\s+[a-zA-Z0-9\-_.=]+").unwrap());

/// `apikey=xxx`, `token: xxx`, `"password": "xxx"`, and similar `key = value`
/// shapes for any name in [`SECRET_KEYS`], inside a query string, a JSON blob,
/// or a plain log line.
static FIELD_SECRET: LazyLock<regex::Regex> = LazyLock::new(|| {
    let keys = SECRET_KEYS.join("|");
    regex::Regex::new(&format!(r#"(?i)\b({keys})\b\s*[=:]\s*"?([^\s"'&,}}]+)"#)).unwrap()
});

/// The same `key=value` shape, but only when the value is quoted. A bare
/// `apikey=deadbeef` in a URL is left to [`redact_url`], which parses the URL
/// and keeps the rest of the query string intact.
static QUOTED_FIELD_SECRET: LazyLock<regex::Regex> = LazyLock::new(|| {
    let keys = SECRET_KEYS.join("|");
    regex::Regex::new(&format!(r#"(?i)\b({keys})"?\s*[=:]\s*"([^"]*)""#)).unwrap()
});

/// Basic-auth userinfo in a URL (`scheme://user:pass@host`).
static URL_USERINFO: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?i)([a-z][a-z0-9+.\-]*://)[^/\s:@]+:[^/\s@]+@").unwrap());

/// Redacts anything that looks like a secret in free-form text: a log line, an
/// error message, a formatted request or response dump.
///
/// This is the general-purpose pass used before a line ever enters the
/// in-memory log buffer, and again defensively on anything a debug endpoint
/// returns. It does not require well-formed URLs the way [`redact_url`] does,
/// so it catches secrets embedded in arbitrary text too.
pub fn redact_secrets(text: &str) -> String {
    let text = URL_USERINFO.replace_all(text, "$1REDACTED:REDACTED@");
    let text = QUOTED_FIELD_SECRET.replace_all(&text, |caps: &regex::Captures| {
        format!("{}=\"REDACTED\"", &caps[1])
    });
    let text = FIELD_SECRET.replace_all(&text, |caps: &regex::Captures| {
        format!("{}=REDACTED", &caps[1])
    });
    let text = BEARER.replace_all(&text, "Bearer REDACTED");
    text.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_url_query_secrets_and_basic_auth() {
        let out = redact_url("https://c411.org/api?t=get&id=abc&apikey=SECRET");
        assert!(!out.contains("SECRET"), "{out}");
        assert!(out.contains("id=abc"));
        assert!(!redact_url("https://u:pw@x.test/a.torrent").contains("pw"));
        assert!(!redact_url("magnet:?xt=urn:btih:abc&tr=x&passkey=SECRET").contains("SECRET"));
    }

    #[test]
    fn redacts_apikey_in_log_text() {
        let line =
            "indexer request failed: GET https://indexer.example/api?apikey=deadbeef1234&t=search";
        let out = redact_secrets(line);
        assert!(!out.contains("deadbeef1234"), "{out}");
        assert!(out.contains("apikey=REDACTED"));
    }

    #[test]
    fn redacts_bearer_tokens() {
        let line = "calling seerr: Authorization: Bearer abc123.def456";
        let out = redact_secrets(line);
        assert!(!out.contains("abc123.def456"), "{out}");
        assert!(out.to_lowercase().contains("bearer redacted"));
    }

    #[test]
    fn redacts_basic_auth_in_free_text() {
        let line = "qbittorrent login at https://admin:supersecret@qbit.local:8080/api failed";
        let out = redact_secrets(line);
        assert!(!out.contains("supersecret"), "{out}");
    }

    #[test]
    fn redacts_password_and_token_fields() {
        let line = r#"saved download client {"password": "hunter2", "token":"xyz"}"#;
        let out = redact_secrets(line);
        assert!(!out.contains("hunter2"), "{out}");
        assert!(!out.contains("xyz"), "{out}");
    }

    #[test]
    fn leaves_ordinary_text_untouched() {
        let line = "scan finished: 42 items added, 3 skipped";
        assert_eq!(redact_secrets(line), line);
    }
}
