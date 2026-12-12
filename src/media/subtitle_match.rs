//! Score a subtitle against the video it will play with.
//!
//! Bazarr-like matching: a subtitle is worth taking when its release name
//! carries the same resolution, source, group and edition as the file, and when
//! its frame rate matches. Downloads break ties.
//!
//! Frame rate is also the one mismatch we can repair without guessing: a
//! subtitle authored for a 25 fps release played on a 23.976 fps file drifts by
//! 4.27 %, and scaling every timestamp by `hit_fps / media_fps` puts it back.

use crate::domain::quality::Quality;

/// What we know about the video file a subtitle will play with.
#[derive(Debug, Clone, Copy, Default)]
pub struct MediaRef<'a> {
    /// File name, for example `Show.S01E01.1080p.WEB-DL-AMB3R.mkv`.
    pub name: &'a str,
    pub duration: Option<f64>,
    pub fps: Option<f64>,
}

/// What we know about one subtitle offered by the provider.
#[derive(Debug, Clone, Copy, Default)]
pub struct HitRef<'a> {
    pub release: Option<&'a str>,
    pub fps: Option<f64>,
    pub downloads: i64,
}

/// Why a hit scored what it scored, so the interface can say it in words.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Match {
    /// 0 to 100.
    pub score: u32,
    /// `Some(true)` same resolution, `Some(false)` different, `None` unknown.
    pub resolution: Option<bool>,
    pub source: Option<bool>,
    pub group: bool,
    pub edition: Option<bool>,
    pub fps: Option<bool>,
}

/// Score one hit against the media file.
pub fn score(media: MediaRef<'_>, hit: HitRef<'_>) -> Match {
    let mut score: i32 = 30;
    let file = Tags::parse(media.name);
    let release = Tags::parse(hit.release.unwrap_or_default());

    let resolution = same(file.resolution, release.resolution);
    score += match resolution {
        Some(true) => 25,
        Some(false) => -15,
        None => 0,
    };
    let source = same(
        file.source.map(source_family),
        release.source.map(source_family),
    );
    score += match source {
        Some(true) => 15,
        Some(false) => -8,
        None => 0,
    };
    let group = file.group.is_some() && file.group == release.group;
    if group {
        score += 20;
    }
    let edition = same(file.edition, release.edition);
    score += match edition {
        Some(true) => 10,
        Some(false) => -10,
        None => 0,
    };
    let fps = match (media.fps, hit.fps) {
        (Some(a), Some(b)) if (a - b).abs() <= 0.02 => Some(true),
        (Some(a), Some(b)) if (a - b).abs() > 0.1 => Some(false),
        _ => None,
    };
    score += match fps {
        Some(true) => 15,
        Some(false) => -10,
        None => 0,
    };
    // A well-downloaded subtitle is more likely to be correct; the curve
    // saturates so a 100k-download classic does not outrank a perfect match.
    score += ((hit.downloads.max(0) as f64 + 1.0).log10() * 5.0).round() as i32;

    Match {
        score: score.clamp(0, 100) as u32,
        resolution,
        source,
        group,
        edition,
        fps,
    }
}

fn same(a: Option<&str>, b: Option<&str>) -> Option<bool> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a == b),
        _ => None,
    }
}

/// The parts of a release name the scoring compares.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tags {
    pub resolution: Option<&'static str>,
    pub source: Option<&'static str>,
    pub group: Option<String>,
    pub edition: Option<&'static str>,
}

const EDITIONS: [&str; 8] = [
    "extended",
    "unrated",
    "directors cut",
    "directors",
    "remastered",
    "imax",
    "theatrical",
    "criterion",
];

impl Tags {
    /// Read the comparable parts out of a release name.
    pub fn parse(name: &str) -> Tags {
        let lower = name.to_ascii_lowercase();
        let stem = lower
            .rsplit_once('.')
            .filter(|(_, ext)| ext.len() <= 4)
            .map(|(stem, _)| stem)
            .unwrap_or(&lower);
        // A group sits after the last dash, and only when that dash is not part
        // of the source token itself (`WEB-DL`).
        let group = stem
            .rsplit_once('-')
            .filter(|(_, group)| !group.is_empty() && group.len() <= 20)
            .map(|(_, group)| group.to_string());
        let edition = EDITIONS
            .iter()
            .find(|edition| lower.replace('.', " ").contains(**edition))
            .copied();
        let resolution = Quality::detect(&lower);
        Tags {
            resolution: (resolution != Quality::Unknown).then(|| resolution.as_str()),
            source: source_of(&lower),
            group: group.filter(|group| !is_source_word(group)),
            edition,
        }
    }
}

/// Web-DL, WEBRip and WEB name the same origin: a copy taken from a streaming
/// service. They differ in how it was cut, not in which picture they hold, so a
/// WEBRip subtitle fits a WEB-DL file and the other way round.
fn source_family(source: &str) -> &str {
    match source {
        "web-dl" | "webrip" => "web",
        other => other,
    }
}

/// The source family a release name carries, if any.
fn source_of(lower: &str) -> Option<&'static str> {
    const SOURCES: [(&str, &str); 8] = [
        ("web-dl", "web-dl"),
        ("webdl", "web-dl"),
        ("webrip", "webrip"),
        ("web", "web"),
        ("remux", "remux"),
        ("bluray", "bluray"),
        ("blu-ray", "bluray"),
        ("bdrip", "bluray"),
    ];
    SOURCES
        .iter()
        .find(|(needle, _)| lower.contains(needle))
        .map(|(_, family)| *family)
        .or_else(|| {
            ["hdtv", "dvdrip", "dvd", "hddvd"]
                .iter()
                .find(|needle| lower.contains(*needle))
                .map(|needle| match *needle {
                    "hdtv" => "hdtv",
                    "hddvd" => "hd-dvd",
                    _ => "dvd",
                })
        })
}

/// Words that follow a dash in a release name without being a group.
fn is_source_word(word: &str) -> bool {
    matches!(word, "dl" | "rip" | "ray" | "web" | "hdr" | "dv" | "hevc")
}

/// Scale every timestamp of an SRT or WebVTT file by `factor`.
///
/// Returns `None` when the factor is too close to 1 to matter, too far to be a
/// frame-rate difference, or when the payload holds no cue at all. Timestamps
/// are the only thing touched, so the text is preserved byte for byte.
pub fn retime(bytes: &[u8], factor: f64) -> Option<Vec<u8>> {
    if !(0.85..=1.18).contains(&factor) || (factor - 1.0).abs() < 0.002 {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    // WebVTT separates the milliseconds with a dot; rewriting it with a comma
    // would make the file invalid for the player.
    let separator = if text.trim_start().starts_with("WEBVTT") {
        '.'
    } else {
        ','
    };
    let mut out = String::with_capacity(text.len());
    let mut scaled = 0usize;
    for line in text.lines() {
        match scale_line(line, factor, separator) {
            Some(line) => {
                scaled += 1;
                out.push_str(&line);
            }
            None => out.push_str(line),
        }
        out.push('\n');
    }
    (scaled > 0).then(|| out.into_bytes())
}

/// The frame-rate factor that turns a subtitle made for `hit` into one for
/// `media`, or `None` when the two agree or either is unknown.
pub fn fps_factor(media: Option<f64>, hit: Option<f64>) -> Option<f64> {
    let (media, hit) = (media?, hit?);
    if media <= 1.0 || hit <= 1.0 {
        return None;
    }
    let factor = hit / media;
    ((factor - 1.0).abs() >= 0.002).then_some(factor)
}

/// How far the subtitle length is from the media length, in percent.
pub fn drift_percent(media: Option<f64>, subtitle: Option<f64>) -> Option<f64> {
    let (media, subtitle) = (media?, subtitle?);
    if media <= 1.0 || subtitle <= 1.0 {
        return None;
    }
    Some(((subtitle / media - 1.0) * 100.0 * 10.0).round() / 10.0)
}

/// Length of the last cue in an SRT or WebVTT payload, in seconds.
pub fn duration_seconds(bytes: &[u8]) -> Option<f64> {
    let text = String::from_utf8_lossy(bytes);
    text.lines()
        .filter_map(|line| {
            let (_, end) = line.split_once("-->")?;
            let end = end.split_whitespace().next()?;
            timestamp(end)
        })
        .fold(None, |longest: Option<f64>, end| {
            Some(longest.map_or(end, |l| l.max(end)))
        })
}

/// Seconds from `HH:MM:SS,mmm` or `HH:MM:SS.mmm`.
fn timestamp(value: &str) -> Option<f64> {
    let value = value.trim().replace(',', ".");
    let mut parts = value.split(':');
    let hours: f64 = parts.next()?.parse().ok()?;
    let minutes: f64 = parts.next()?.parse().ok()?;
    let seconds: f64 = parts.next()?.parse().ok()?;
    Some(hours * 3600.0 + minutes * 60.0 + seconds)
}

/// Format seconds back as `HH:MM:SS,mmm`.
fn stamp(seconds: f64, separator: char) -> String {
    let total_ms = (seconds.max(0.0) * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    format!(
        "{:02}:{:02}:{:02}{}{:03}",
        total_s / 3600,
        (total_s / 60) % 60,
        total_s % 60,
        separator,
        ms
    )
}

/// Rewrite the two timestamps of a cue line, leaving anything else alone.
fn scale_line(line: &str, factor: f64, separator: char) -> Option<String> {
    let (start, rest) = line.split_once("-->")?;
    let start = start.trim();
    let (end, tail) = match rest.trim().split_once(char::is_whitespace) {
        Some((end, tail)) => (end, format!(" {tail}")),
        None => (rest.trim(), String::new()),
    };
    let (start, end) = (timestamp(start)?, timestamp(end)?);
    Some(format!(
        "{} --> {}{}",
        stamp(start * factor, separator),
        stamp(end * factor, separator),
        tail
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media(name: &str) -> MediaRef<'_> {
        MediaRef {
            name,
            duration: None,
            fps: Some(23.976),
        }
    }

    #[test]
    fn a_matching_release_scores_high() {
        let m = score(
            media("Show.S01E01.1080p.WEB-DL.AMB3R.mkv"),
            HitRef {
                release: Some("Show.S01E01.1080p.WEB-DL.AMB3R"),
                fps: Some(23.976),
                downloads: 4200,
            },
        );
        assert_eq!(m.resolution, Some(true));
        assert_eq!(m.source, Some(true));
        assert!(m.group, "the group AMB3R is the same");
        assert_eq!(m.fps, Some(true));
        assert!(m.score >= 95, "score was {}", m.score);
    }

    #[test]
    fn a_wrong_resolution_and_frame_rate_scores_low() {
        let m = score(
            media("Show.S01E01.1080p.WEB-DL.AMB3R.mkv"),
            HitRef {
                release: Some("Show.S01E01.2160p.BluRay.OTHER"),
                fps: Some(25.0),
                downloads: 3,
            },
        );
        assert_eq!(m.resolution, Some(false));
        assert_eq!(m.source, Some(false));
        assert!(!m.group);
        assert_eq!(m.fps, Some(false));
        assert!(m.score <= 25, "score was {}", m.score);
    }

    #[test]
    fn an_unknown_release_keeps_a_neutral_score() {
        let m = score(
            media("Show.S01E01.1080p.WEB-DL.AMB3R.mkv"),
            HitRef {
                release: None,
                fps: None,
                downloads: 0,
            },
        );
        assert_eq!(m.score, 30);
        assert_eq!(m.resolution, None);
    }

    #[test]
    fn a_webrip_subtitle_fits_a_web_dl_file() {
        let m = score(
            media("Aftersun.2022.SUBFRENCH.1080p.WEB.H264-kazui.mkv"),
            HitRef {
                release: Some("Aftersun.2022.PROPER.1080p.WEBRip.x265-RARBG"),
                fps: None,
                downloads: 0,
            },
        );
        assert_eq!(m.source, Some(true));
    }

    #[test]
    fn the_web_dl_source_is_not_read_as_a_group() {
        let tags = Tags::parse("Show.S01E01.1080p.WEB-DL");
        assert_eq!(tags.source, Some("web-dl"));
        assert_eq!(tags.group.as_deref(), None);
    }

    #[test]
    fn an_edition_is_compared_when_both_names_have_one() {
        let m = score(
            media("Film.2020.Extended.1080p.BluRay-GRP.mkv"),
            HitRef {
                release: Some("Film.2020.Theatrical.1080p.BluRay-GRP"),
                fps: None,
                downloads: 0,
            },
        );
        assert_eq!(m.edition, Some(false));
    }

    #[test]
    fn a_frame_rate_difference_becomes_a_factor() {
        let factor = fps_factor(Some(23.976), Some(25.0)).unwrap();
        assert!((factor - 1.0427).abs() < 0.001, "factor was {factor}");
        assert_eq!(fps_factor(Some(25.0), Some(25.0)), None);
        assert_eq!(fps_factor(Some(25.0), None), None);
    }

    #[test]
    fn retiming_scales_both_timestamps_and_keeps_the_text() {
        let srt = b"1\n00:00:10,000 --> 00:00:12,000\nHello there\n\n";
        let out = retime(srt, 1.0427).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("00:00:10,427 --> 00:00:12,512"), "{text}");
        assert!(text.contains("Hello there"));
    }

    #[test]
    fn retiming_refuses_what_is_not_a_frame_rate_gap() {
        let srt = b"1\n00:00:10,000 --> 00:00:12,000\nHello\n\n";
        assert!(retime(srt, 1.0005).is_none(), "a rounding difference");
        assert!(retime(srt, 3.0).is_none(), "not a plausible drift");
        assert!(retime(b"no cue here", 1.04).is_none(), "no timestamp");
    }

    #[test]
    fn webvtt_timestamps_are_read_too() {
        let vtt = b"WEBVTT\n\n00:00:05.500 --> 00:00:07.000\nHi\n";
        assert_eq!(duration_seconds(vtt), Some(7.0));
        let out = String::from_utf8(retime(vtt, 1.0427).unwrap()).unwrap();
        assert!(out.contains("00:00:05.735 --> 00:00:07.299"), "{out}");
        assert!(out.starts_with("WEBVTT"));
    }

    #[test]
    fn the_drift_is_reported_in_percent() {
        assert_eq!(drift_percent(Some(6000.0), Some(6256.0)), Some(4.3));
        assert_eq!(drift_percent(Some(6000.0), None), None);
    }
}
