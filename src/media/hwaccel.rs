//! Hardware transcode capability detection.
//!
//! The module asks the local `ffmpeg` which hardware encoders it exposes. Set
//! `ONERARRT_HWACCEL` to a comma separated list to skip the probe and choose
//! the encoders yourself.

use std::process::Command;

use crate::ffmpeg;
use serde::{Deserialize, Serialize};

/// Environment variable that overrides hardware detection.
pub const ENV_OVERRIDE: &str = "ONERARRT_HWACCEL";

/// A hardware acceleration backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HwAccel {
    Vaapi,
    Qsv,
    Nvenc,
    VideoToolbox,
    Amf,
    Software,
}

impl HwAccel {
    /// The token used in `ONERARRT_HWACCEL` and in serialized output.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vaapi => "vaapi",
            Self::Qsv => "qsv",
            Self::Nvenc => "nvenc",
            Self::VideoToolbox => "videotoolbox",
            Self::Amf => "amf",
            Self::Software => "software",
        }
    }

    /// The ffmpeg H.264 encoder for this backend.
    pub const fn encoder(self) -> &'static str {
        match self {
            Self::Vaapi => "h264_vaapi",
            Self::Qsv => "h264_qsv",
            Self::Nvenc => "h264_nvenc",
            Self::VideoToolbox => "h264_videotoolbox",
            Self::Amf => "h264_amf",
            Self::Software => "libx264",
        }
    }

    /// Parse one token. Returns `None` for unknown tokens.
    fn from_token(token: &str) -> Option<Self> {
        match token {
            "vaapi" => Some(Self::Vaapi),
            "qsv" => Some(Self::Qsv),
            "nvenc" => Some(Self::Nvenc),
            "videotoolbox" => Some(Self::VideoToolbox),
            "amf" => Some(Self::Amf),
            "software" => Some(Self::Software),
            _ => None,
        }
    }
}

/// The encoders the current machine supports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HwCapabilities {
    /// Supported backends, best first.
    pub available: Vec<HwAccel>,
    /// The backend to use when the caller has no preference.
    pub preferred: HwAccel,
}

/// The `h264_*` encoder names that map to each backend, in detection order.
const ENCODER_PROBES: &[(&str, HwAccel)] = &[
    ("h264_vaapi", HwAccel::Vaapi),
    ("h264_qsv", HwAccel::Qsv),
    ("h264_nvenc", HwAccel::Nvenc),
    ("h264_videotoolbox", HwAccel::VideoToolbox),
    ("h264_amf", HwAccel::Amf),
];

/// Detect the hardware acceleration backends this machine supports.
///
/// `ONERARRT_HWACCEL` overrides the probe. The result always contains
/// [`HwAccel::Software`].
pub fn detect() -> HwCapabilities {
    let override_value = std::env::var(ENV_OVERRIDE).ok();
    resolve(override_value.as_deref(), &probe_encoders())
}

/// Parse a comma separated override list.
///
/// Tokens are trimmed and lowercased. Unknown and duplicate tokens are
/// dropped, and order is preserved.
pub fn parse_env_list(raw: &str) -> Vec<HwAccel> {
    let mut out = Vec::new();
    for token in raw.split(',') {
        let token = token.trim().to_ascii_lowercase();
        let Some(accel) = HwAccel::from_token(&token) else {
            continue;
        };
        if !out.contains(&accel) {
            out.push(accel);
        }
    }
    out
}

/// Combine an optional override with probe results.
///
/// An override that yields no valid tokens falls back to the probe. Software is
/// always appended, and the first entry becomes the preferred backend.
fn resolve(override_value: Option<&str>, probed: &[HwAccel]) -> HwCapabilities {
    let from_override = override_value
        .map(parse_env_list)
        .filter(|list| !list.is_empty());
    let mut available = from_override.unwrap_or_else(|| probed.to_vec());

    if !available.contains(&HwAccel::Software) {
        available.push(HwAccel::Software);
    }
    let preferred = available[0];
    HwCapabilities {
        available,
        preferred,
    }
}

/// List the hardware backends that `ffmpeg -encoders` reports.
///
/// Returns only [`HwAccel::Software`] when `ffmpeg` is missing or fails.
fn probe_encoders() -> Vec<HwAccel> {
    let output = Command::new(ffmpeg::program())
        .args(["-hide_banner", "-encoders"])
        .output();

    let text = match output {
        Ok(output) => {
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            text
        }
        Err(_) => return vec![HwAccel::Software],
    };

    let mut found = Vec::new();
    for (encoder, accel) in ENCODER_PROBES {
        if text.contains(encoder) {
            found.push(*accel);
        }
    }
    found.push(HwAccel::Software);
    found
}

/// The ffmpeg decoder arguments for a backend.
///
/// Software needs no flag, so the result is empty.
pub fn ffmpeg_hwaccel_args(accel: HwAccel) -> Vec<String> {
    let flag = match accel {
        HwAccel::Vaapi => "vaapi",
        HwAccel::Qsv => "qsv",
        HwAccel::Nvenc => "cuda",
        HwAccel::VideoToolbox => "videotoolbox",
        HwAccel::Amf => "d3d11va",
        HwAccel::Software => return Vec::new(),
    };
    vec!["-hwaccel".to_string(), flag.to_string()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_env_list_accepts_tokens_in_order() {
        assert_eq!(
            parse_env_list("vaapi,nvenc"),
            vec![HwAccel::Vaapi, HwAccel::Nvenc]
        );
    }

    #[test]
    fn parse_env_list_trims_and_lowercases() {
        assert_eq!(
            parse_env_list(" VAAPI , VideoToolbox "),
            vec![HwAccel::Vaapi, HwAccel::VideoToolbox]
        );
    }

    #[test]
    fn parse_env_list_drops_unknown_and_duplicates() {
        assert_eq!(
            parse_env_list("qsv,metal,qsv,amf"),
            vec![HwAccel::Qsv, HwAccel::Amf]
        );
    }

    #[test]
    fn parse_env_list_empty_is_empty() {
        assert!(parse_env_list("").is_empty());
        assert!(parse_env_list(" , ").is_empty());
    }

    #[test]
    fn resolve_appends_software_to_override() {
        let caps = resolve(Some("vaapi"), &[]);
        assert_eq!(caps.available, vec![HwAccel::Vaapi, HwAccel::Software]);
        assert_eq!(caps.preferred, HwAccel::Vaapi);
    }

    #[test]
    fn resolve_software_always_present() {
        let caps = resolve(None, &[]);
        assert_eq!(caps.available, vec![HwAccel::Software]);
        assert_eq!(caps.preferred, HwAccel::Software);

        let caps = resolve(None, &[HwAccel::Nvenc]);
        assert_eq!(caps.available, vec![HwAccel::Nvenc, HwAccel::Software]);
        assert_eq!(caps.preferred, HwAccel::Nvenc);

        let caps = resolve(Some("software"), &[HwAccel::Vaapi]);
        assert_eq!(caps.available, vec![HwAccel::Software]);
        assert_eq!(caps.preferred, HwAccel::Software);
    }

    #[test]
    fn resolve_invalid_override_falls_back_to_probe() {
        let caps = resolve(Some("bogus"), &[HwAccel::Qsv]);
        assert_eq!(caps.available, vec![HwAccel::Qsv, HwAccel::Software]);
        assert_eq!(caps.preferred, HwAccel::Qsv);
    }

    #[test]
    fn ffmpeg_args_match_each_backend() {
        assert_eq!(
            ffmpeg_hwaccel_args(HwAccel::Vaapi),
            vec!["-hwaccel".to_string(), "vaapi".to_string()]
        );
        assert_eq!(
            ffmpeg_hwaccel_args(HwAccel::Qsv),
            vec!["-hwaccel".to_string(), "qsv".to_string()]
        );
        assert_eq!(
            ffmpeg_hwaccel_args(HwAccel::Nvenc),
            vec!["-hwaccel".to_string(), "cuda".to_string()]
        );
        assert_eq!(
            ffmpeg_hwaccel_args(HwAccel::VideoToolbox),
            vec!["-hwaccel".to_string(), "videotoolbox".to_string()]
        );
        assert_eq!(
            ffmpeg_hwaccel_args(HwAccel::Amf),
            vec!["-hwaccel".to_string(), "d3d11va".to_string()]
        );
        assert!(ffmpeg_hwaccel_args(HwAccel::Software).is_empty());
    }

    #[test]
    fn serde_tokens_match_env_tokens() {
        let json = serde_json::to_string(&HwAccel::VideoToolbox).unwrap();
        assert_eq!(json, "\"videotoolbox\"");
        let parsed: HwAccel = serde_json::from_str("\"amf\"").unwrap();
        assert_eq!(parsed, HwAccel::Amf);
    }
}
