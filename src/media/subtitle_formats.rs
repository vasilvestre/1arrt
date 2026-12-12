//! Turn whatever a subtitle provider hands back into plain SRT or WebVTT.
//!
//! Providers disagree on packaging. Some send a bare `.srt`, some a zip
//! archive, and the archive may hold an ASS script that no player of ours
//! reads. Everything funnels through [`plain`] so the rest of the code only
//! ever sees a sidecar it can write and serve.

use std::io::Read;

/// The text form we hand back, named by the extension it wants on disk.
pub const SRT: &str = "srt";
pub const VTT: &str = "vtt";

/// Unpack a provider payload into a subtitle file and its extension.
///
/// A zip archive is searched for the first readable subtitle entry. Returns
/// `None` when nothing inside looks like a subtitle, so the caller reports a
/// clear failure instead of writing binary garbage next to a film.
pub fn plain(bytes: &[u8]) -> Option<(Vec<u8>, &'static str)> {
    if bytes.starts_with(b"PK\x03\x04") {
        return from_archive(bytes);
    }
    convert(bytes)
}

/// Read the first subtitle entry of a zip archive.
fn from_archive(bytes: &[u8]) -> Option<(Vec<u8>, &'static str)> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut chosen: Option<(Vec<u8>, &'static str)> = None;
    for index in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(index) else {
            continue;
        };
        if !entry.is_file() {
            continue;
        }
        let name = entry.name().to_ascii_lowercase();
        let rank = if name.ends_with(".srt") {
            0
        } else if name.ends_with(".vtt") {
            1
        } else if name.ends_with(".ass") || name.ends_with(".ssa") {
            2
        } else {
            continue;
        };
        let mut body = Vec::new();
        if entry.read_to_end(&mut body).is_err() {
            continue;
        }
        let Some(converted) = convert(&body) else {
            continue;
        };
        // A plain text file beats a converted one, whatever the archive order.
        let better = match &chosen {
            None => true,
            Some((_, ext)) => rank_of(ext) > rank,
        };
        if better {
            chosen = Some(converted);
        }
        if rank == 0 {
            break;
        }
    }
    chosen
}

fn rank_of(extension: &str) -> u8 {
    match extension {
        SRT => 2,
        VTT => 1,
        _ => 0,
    }
}

/// Recognise the text form and convert ASS or SSA when needed.
fn convert(bytes: &[u8]) -> Option<(Vec<u8>, &'static str)> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with("WEBVTT") {
        return Some((text.as_bytes().to_vec(), VTT));
    }
    if text.contains("[Script Info]") || text.contains("Dialogue:") {
        return ass_to_srt(text).map(|srt| (srt.into_bytes(), SRT));
    }
    if text.contains("-->") {
        return Some((text.as_bytes().to_vec(), SRT));
    }
    None
}

/// Rewrite an ASS or SSA script as SRT.
///
/// Only the cue times and the text matter for playback, so styles, positioning
/// and override tags are dropped.
pub fn ass_to_srt(script: &str) -> Option<String> {
    let mut fields: Vec<String> = Vec::new();
    let mut cues: Vec<(String, String, String)> = Vec::new();
    for line in script.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Format:") {
            fields = rest
                .split(',')
                .map(|field| field.trim().to_ascii_lowercase())
                .collect();
            continue;
        }
        let Some(body) = line.strip_prefix("Dialogue:") else {
            continue;
        };
        if fields.is_empty() {
            return None;
        }
        let parts: Vec<&str> = body.splitn(fields.len(), ',').collect();
        if parts.len() < fields.len() {
            continue;
        }
        let pick = |name: &str| {
            fields
                .iter()
                .position(|field| field == name)
                .and_then(|index| parts.get(index).copied())
                .map(str::trim)
        };
        let (Some(start), Some(end), Some(text)) = (pick("start"), pick("end"), pick("text"))
        else {
            continue;
        };
        let (Some(start), Some(end)) = (ass_time(start), ass_time(end)) else {
            continue;
        };
        let text = clean_ass_text(text);
        if text.is_empty() {
            continue;
        }
        cues.push((start, end, text));
    }
    if cues.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (index, (start, end, text)) in cues.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            index + 1,
            start,
            end,
            text
        ));
    }
    Some(out)
}

/// `0:02:07.35` or `1:02:07.35` into `00:02:07,350`.
fn ass_time(value: &str) -> Option<String> {
    let mut parts = value.split(':');
    let hours: f64 = parts.next()?.trim().parse().ok()?;
    let minutes: f64 = parts.next()?.trim().parse().ok()?;
    let seconds: f64 = parts.next()?.trim().parse().ok()?;
    let total = hours * 3600.0 + minutes * 60.0 + seconds;
    if !total.is_finite() || total < 0.0 {
        return None;
    }
    let millis = (total * 1000.0).round() as u64;
    Some(format!(
        "{:02}:{:02}:{:02},{:03}",
        millis / 3_600_000,
        (millis / 60_000) % 60,
        (millis / 1000) % 60,
        millis % 1000
    ))
}

/// Drop `{\pos(…)}` style overrides and turn hard breaks into newlines.
fn clean_ass_text(text: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '\\' if depth == 0 => match chars.peek() {
                Some('N') | Some('n') => {
                    chars.next();
                    out.push('\n');
                }
                Some('h') => {
                    chars.next();
                    out.push(' ');
                }
                _ => out.push(c),
            },
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = "\
[Script Info]
ScriptType: v4.00+

[V4+ Styles]
Format: Name, Fontname
Style: Default,Arial

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:07.35,0:00:09.00,Default,,0,0,0,,{\\an8}Bonjour, toi.
Dialogue: 0,0:01:02.50,0:01:04.00,Default,,0,0,0,,Deux\\Nlignes
Comment: 0,0:01:05.00,0:01:06.00,Default,,0,0,0,,ignore me
";

    #[test]
    fn an_ass_script_becomes_srt_with_plain_text() {
        let srt = ass_to_srt(SCRIPT).expect("convert");
        assert!(
            srt.starts_with("1\n00:00:07,350 --> 00:00:09,000\nBonjour, toi.\n"),
            "{srt}"
        );
        assert!(
            srt.contains("00:01:02,500 --> 00:01:04,000\nDeux\nlignes"),
            "{srt}"
        );
        assert!(!srt.contains("\\N"), "{srt}");
        assert!(!srt.contains("ignore me"), "{srt}");
        assert!(!srt.contains("{\\an8}"), "{srt}");
    }

    #[test]
    fn plain_forms_are_recognised() {
        let srt = b"1\n00:00:01,000 --> 00:00:02,000\nSalut\n";
        assert_eq!(plain(srt), Some((srt.to_vec(), SRT)));
        let vtt = b"WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nSalut\n";
        assert_eq!(plain(vtt), Some((vtt.to_vec(), VTT)));
        assert_eq!(plain(SCRIPT.as_bytes()).map(|(_, ext)| ext), Some(SRT));
        assert_eq!(plain(b"not a subtitle"), None);
    }

    #[test]
    fn an_archive_gives_up_its_subtitle() {
        use std::io::Write;
        let mut buffer = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("readme.txt", options).unwrap();
            writer.write_all(b"hello").unwrap();
            writer.start_file("Show.S01E01.ass", options).unwrap();
            writer.write_all(SCRIPT.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let (bytes, extension) = plain(buffer.get_ref()).expect("unpack");
        assert_eq!(extension, SRT);
        assert!(String::from_utf8_lossy(&bytes).contains("Bonjour, toi."));
    }
}
