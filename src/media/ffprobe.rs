use serde::{Deserialize, Serialize};
use std::process::Command;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProbeResult {
    #[serde(default)]
    pub format: FormatInfo,
    #[serde(default)]
    pub streams: Vec<StreamInfo>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct FormatInfo {
    pub duration: Option<String>,
    pub format_name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct StreamInfo {
    #[serde(default)]
    pub index: Option<u32>,
    pub codec_type: Option<String>,
    pub codec_name: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub channels: Option<u32>,
    #[serde(default)]
    pub tags: Tags,
    #[serde(default)]
    pub disposition: Disposition,
    #[serde(default)]
    pub color_transfer: Option<String>,
    #[serde(default)]
    pub color_primaries: Option<String>,
    #[serde(default)]
    pub pix_fmt: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Tags {
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Disposition {
    #[serde(default)]
    pub default: i64,
    #[serde(default)]
    pub forced: i64,
}

/// One audio or subtitle stream the player can select.
#[derive(Debug, Clone, Serialize)]
pub struct TrackInfo {
    /// Absolute stream index. Pass it back as `audio_track` or `subtitle_track`.
    pub index: u32,
    pub codec: String,
    pub language: Option<String>,
    pub title: Option<String>,
    pub default: bool,
    /// Image subtitles (PGS, VobSub) cannot become WebVTT; the server burns them in.
    pub image: bool,
    pub channels: Option<u32>,
}

/// Subtitle codecs that carry pictures instead of text.
pub fn is_image_subtitle(codec: &str) -> bool {
    matches!(
        codec,
        "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle" | "xsub" | "dvb_teletext"
    )
}

/// List the audio and subtitle streams of a file. `(audio, subtitles)`.
pub fn tracks(path: &str) -> anyhow::Result<(Vec<TrackInfo>, Vec<TrackInfo>)> {
    let probe = probe(path)?;
    let mut audio = Vec::new();
    let mut subtitles = Vec::new();
    for stream in probe.streams {
        let Some(kind) = stream.codec_type.as_deref() else {
            continue;
        };
        if kind != "audio" && kind != "subtitle" {
            continue;
        }
        let Some(index) = stream.index else {
            continue;
        };
        let codec = stream.codec_name.unwrap_or_default();
        let track = TrackInfo {
            index,
            image: kind == "subtitle" && is_image_subtitle(&codec),
            codec,
            language: stream.tags.language,
            title: stream.tags.title,
            default: stream.disposition.default != 0,
            channels: stream.channels,
        };
        if kind == "audio" {
            audio.push(track);
        } else {
            subtitles.push(track);
        }
    }
    Ok((audio, subtitles))
}

pub fn available() -> bool {
    Command::new("ffprobe")
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn probe(path: &str) -> anyhow::Result<ProbeResult> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
            path,
        ])
        .output()?;
    if !out.status.success() {
        return Err(anyhow::anyhow!("ffprobe failed"));
    }
    let r: ProbeResult = serde_json::from_slice(&out.stdout)?;
    Ok(r)
}
