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
    /// Frame rate as ffprobe reports it, for example `24000/1001`.
    #[serde(default)]
    pub avg_frame_rate: Option<String>,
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

/// Audio languages present in a file, as canonical codes. `None` when ffprobe
/// is missing or fails: the caller then trusts the release name.
pub fn audio_languages(path: &std::path::Path) -> Option<Vec<&'static str>> {
    let (audio, _) = tracks(path.to_str()?).ok()?;
    let mut languages = Vec::new();
    for track in audio {
        let Some(tag) = track.language.as_deref() else {
            continue;
        };
        let Some(code) = crate::domain::languages::canonical_language(tag) else {
            continue;
        };
        if !languages.contains(&code) {
            languages.push(code);
        }
    }
    Some(languages)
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

/// Length of the media file in seconds.
pub fn duration_seconds(path: &str) -> Option<f64> {
    probe(path)
        .ok()?
        .format
        .duration
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| *d > 0.0)
}

/// Frame rate of the first video stream, in frames per second.
pub fn video_fps(path: &str) -> Option<f64> {
    let result = probe(path).ok()?;
    let raw = result
        .streams
        .iter()
        .filter(|s| s.codec_type.as_deref() == Some("video"))
        .find_map(|s| s.avg_frame_rate.as_deref())?;
    let fps = parse_fps(raw)?;
    (fps > 1.0).then_some(fps)
}

/// Parse `24000/1001` or `25` into frames per second.
pub fn parse_fps(value: &str) -> Option<f64> {
    match value.trim().split_once('/') {
        Some((num, den)) => {
            let num: f64 = num.parse().ok()?;
            let den: f64 = den.parse().ok()?;
            (den != 0.0).then(|| num / den)
        }
        None => value.trim().parse().ok(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    pub start_seconds: f64,
    pub name: String,
}

/// Parse `ffprobe -show_chapters -of json` output.
pub fn parse_chapters(json: &str) -> Vec<Chapter> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for chapter in value["chapters"].as_array().into_iter().flatten() {
        let start = chapter["start_time"]
            .as_str()
            .and_then(|v| v.parse::<f64>().ok())
            .or_else(|| chapter["start_time"].as_f64())
            .unwrap_or(0.0);
        let name = chapter["tags"]["title"].as_str().unwrap_or("").to_string();
        out.push(Chapter {
            start_seconds: start,
            name,
        });
    }
    out
}

/// Read chapters from a media file, returning an empty list on any failure.
pub fn chapters(path: &str) -> Vec<Chapter> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_chapters",
            path,
        ])
        .output();
    match out {
        Ok(out) if out.status.success() => parse_chapters(&String::from_utf8_lossy(&out.stdout)),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod chapter_tests {
    use super::parse_chapters;

    #[test]
    fn parses_chapters() {
        let json = r#"{"chapters":[{"start_time":"0.000000","tags":{"title":"Intro"}},{"start_time":"12.5","tags":{"title":"Main"}}]}"#;
        let chapters = parse_chapters(json);
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[1].name, "Main");
        assert!((chapters[1].start_seconds - 12.5).abs() < 1e-6);
    }

    #[test]
    fn ignores_invalid_json() {
        assert!(parse_chapters("not json").is_empty());
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleStream {
    pub index: u32,
    pub codec: String,
    pub language: Option<String>,
    pub title: Option<String>,
}

/// Parse subtitle streams from `ffprobe -show_streams -of json`.
pub fn parse_subtitle_streams(json: &str) -> Vec<SubtitleStream> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for stream in value["streams"].as_array().into_iter().flatten() {
        if stream["codec_type"].as_str() != Some("subtitle") {
            continue;
        }
        out.push(SubtitleStream {
            index: stream["index"].as_u64().unwrap_or(0) as u32,
            codec: stream["codec_name"].as_str().unwrap_or("").to_string(),
            language: stream["tags"]["language"].as_str().map(str::to_string),
            title: stream["tags"]["title"].as_str().map(str::to_string),
        });
    }
    out
}

/// Detect embedded subtitle streams, returning an empty list on failure.
pub fn subtitle_streams(path: &str) -> Vec<SubtitleStream> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_streams",
            path,
        ])
        .output();
    match out {
        Ok(out) if out.status.success() => {
            parse_subtitle_streams(&String::from_utf8_lossy(&out.stdout))
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod subtitle_stream_tests {
    use super::parse_subtitle_streams;

    #[test]
    fn parses_subtitle_streams() {
        let json = r#"{"streams":[{"index":0,"codec_type":"video"},{"index":2,"codec_type":"subtitle","codec_name":"subrip","tags":{"language":"eng","title":"English"}}]}"#;
        let streams = parse_subtitle_streams(json);
        assert_eq!(streams.len(), 1);
        assert_eq!(streams[0].codec, "subrip");
        assert_eq!(streams[0].language.as_deref(), Some("eng"));
    }
}

/// Find an intro range from chapter names like "Intro" or "Opening".
pub fn intro_range(chapters: &[Chapter]) -> Option<(f64, f64)> {
    for (index, chapter) in chapters.iter().enumerate() {
        let name = chapter.name.to_ascii_lowercase();
        if name.contains("intro") || name.contains("opening") {
            let start = chapter.start_seconds;
            let end = chapters
                .get(index + 1)
                .map(|next| next.start_seconds)
                .unwrap_or(start + 90.0);
            if end > start {
                return Some((start, end));
            }
        }
    }
    None
}

#[cfg(test)]
mod intro_tests {
    use super::{Chapter, intro_range};

    #[test]
    fn detects_intro_chapter() {
        let chapters = vec![
            Chapter {
                start_seconds: 0.0,
                name: "Cold Open".into(),
            },
            Chapter {
                start_seconds: 30.0,
                name: "Intro".into(),
            },
            Chapter {
                start_seconds: 90.0,
                name: "Main".into(),
            },
        ];
        assert_eq!(intro_range(&chapters), Some((30.0, 90.0)));
        assert!(intro_range(&[]).is_none());
    }
}
