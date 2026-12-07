//! Runtime and compile-time feature flags.
//!
//! A feature is a named slice of the application (for example `media` or `arr`).
//! Compile-time Cargo features decide which code is built. The `ONERARRT_FEATURES`
//! environment variable (or the `--features` CLI flag) decides which of those
//! slices run at runtime, so one binary can serve different needs.

use std::env;

/// Canonical feature names.
pub const MEDIA: &str = "media";
pub const ARR: &str = "arr";
pub const PLATFORM: &str = "platform";
/// Remote GPU dispatch through the rrffmpeg ffmpeg wrapper.
pub const RRFFMPEG: &str = "rrffmpeg";
/// Runtime WASM notification-formatter plugins (see docs/interop.md §4.4).
pub const PLUGINS: &str = "plugins";

/// Inbound webhooks for download-client completion.
pub const WEBHOOKS_IN: &str = "webhooks_in";

/// All feature names in a stable order.
pub const ALL: &[&str] = &[MEDIA, ARR, PLATFORM, RRFFMPEG, PLUGINS, WEBHOOKS_IN];

/// Normalize a user-facing feature name to its canonical name.
pub fn canonical(name: &str) -> Option<&'static str> {
    match name.trim().to_ascii_lowercase().as_str() {
        "media" | "core" | "catalog" => Some(MEDIA),
        "arr" | "star-arr" | "*arr" | "release" | "releases" => Some(ARR),
        "platform" | "platforms" | "jellyfin" | "emby" | "media-platform" => Some(PLATFORM),
        "rrffmpeg" | "remote-ffmpeg" | "remote-gpu" | "gpu-worker" => Some(RRFFMPEG),
        "plugins" | "plugin" | "wasm-plugins" => Some(PLUGINS),
        "webhooks_in" | "webhooks-in" | "inbound-webhooks" => Some(WEBHOOKS_IN),
        "all" | "full" => None, // handled by caller
        _ => None,
    }
}

/// Whether a feature is compiled into this binary.
pub fn compiled(name: &str) -> bool {
    let Some(canonical) = canonical(name) else {
        return false;
    };
    #[allow(clippy::match_like_matches_macro)]
    match canonical {
        MEDIA => cfg!(feature = "media"),
        ARR => cfg!(feature = "arr"),
        PLATFORM => cfg!(feature = "platform"),
        RRFFMPEG => cfg!(feature = "rrffmpeg"),
        PLUGINS => cfg!(feature = "plugins"),
        WEBHOOKS_IN => cfg!(feature = "webhooks_in"),
        _ => false,
    }
}

/// Parse the runtime feature list from the environment.
///
/// `ONERARRT_FEATURES` is a comma-separated list. An empty or unset value
/// enables every compiled feature. The special values `all` and `full` enable
/// every compiled feature.
pub fn runtime_list() -> Vec<String> {
    let raw = env::var("ONERARRT_FEATURES").unwrap_or_default();
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether a feature runs at runtime.
pub fn enabled(name: &str) -> bool {
    let Some(canon) = canonical(name) else {
        return false;
    };
    if !compiled(canon) {
        return false;
    }
    let list = runtime_list();
    if list.is_empty() {
        return true;
    }
    if list.iter().any(|item| {
        matches!(
            item.trim().to_ascii_lowercase().as_str(),
            "all" | "full" | "*"
        )
    }) {
        return true;
    }
    list.iter()
        .any(|item| canonical(item).map(|c| c == canon).unwrap_or(false))
}

/// The list of features that are both compiled and enabled at runtime.
pub fn enabled_features() -> Vec<&'static str> {
    ALL.iter().copied().filter(|name| enabled(name)).collect()
}

/// Whether a feature name is known.
pub fn is_known(name: &str) -> bool {
    canonical(name).is_some() || matches!(name.trim().to_ascii_lowercase().as_str(), "all" | "full")
}
