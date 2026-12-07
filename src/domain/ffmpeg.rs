//! The ffmpeg binary used for transcodes and capability probes.
//!
//! A build with the `rrffmpeg` feature can point every call at
//! [rrffmpeg](https://github.com/vasilvestre/rrffmpeg), a drop-in wrapper that
//! runs the job on a GPU worker over SSH. Without the feature the program is
//! always `ffmpeg`, so a trimmed build cannot depend on a remote worker.

/// The binary used when no override applies.
pub const DEFAULT_PROGRAM: &str = "ffmpeg";

/// Environment variable that names the ffmpeg binary.
pub const ENV_PROGRAM: &str = "ONERARRT_FFMPEG";

/// The ffmpeg binary to run.
///
/// The `rrffmpeg` feature makes [`ENV_PROGRAM`] take effect at runtime. Set it
/// to `rrffmpeg` (or its full path) to dispatch transcodes and encoder probes
/// to a GPU worker. The worker list and path maps live in rrffmpeg's own
/// config file.
pub fn program() -> String {
    select(
        crate::features::enabled(crate::features::RRFFMPEG),
        std::env::var(ENV_PROGRAM).ok(),
    )
}

fn select(remote_enabled: bool, configured: Option<String>) -> String {
    match configured {
        Some(program) if remote_enabled && !program.trim().is_empty() => program,
        _ => DEFAULT_PROGRAM.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_ffmpeg() {
        assert_eq!(select(false, None), "ffmpeg");
        assert_eq!(select(true, None), "ffmpeg");
    }

    #[test]
    fn feature_off_ignores_override() {
        assert_eq!(select(false, Some("rrffmpeg".into())), "ffmpeg");
    }

    #[test]
    fn feature_on_reads_override() {
        assert_eq!(select(true, Some("rrffmpeg".into())), "rrffmpeg");
        assert_eq!(
            select(true, Some("/opt/rrffmpeg/bin/ffmpeg".into())),
            "/opt/rrffmpeg/bin/ffmpeg"
        );
    }

    #[test]
    fn blank_override_is_ffmpeg() {
        assert_eq!(select(true, Some("  ".into())), "ffmpeg");
    }
}
