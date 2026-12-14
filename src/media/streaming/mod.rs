//! Playback decisions and HLS transcoding.
//!
//! A [`TranscodeSession`] owns one ffmpeg process and one work directory. Kill
//! and cleanup always happen together so a crashed or dropped session never
//! leaves a process or files behind.

use crate::domain::Error;
use crate::ffmpeg;
use crate::media::ffprobe;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock, RwLock, Weak};
use uuid::Uuid;

pub mod range;

pub use range::{content_type_for, serve_file};

/// Default directory that holds one work dir per transcode session.
pub const DEFAULT_TRANSCODE_BASE: &str = "/tmp/onerarrt-transcode";

pub const HLS_SEGMENT_SECONDS: u32 = 4;

/// Stop ffmpeg once it is this many seconds ahead of the client.
const HLS_LEAD_SECONDS: f64 = 60.0;
/// Resume ffmpeg when the lead falls below this many seconds.
const HLS_LOW_WATER_SECONDS: f64 = 30.0;
/// Keep this much encoded history behind the playhead. Older segments are deleted.
const DEFAULT_HLS_RETENTION_SECONDS: f64 = 600.0;
/// At most this many live sessions for one item.
const MAX_SESSIONS_PER_ITEM: usize = 3;
/// Stop a session that no client has touched for this long.
const DEFAULT_SESSION_TTL_SECONDS: f64 = 1800.0;

fn retention_seconds() -> f64 {
    std::env::var("ONERARRT_HLS_RETENTION_SECONDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_HLS_RETENTION_SECONDS)
}

fn session_ttl_seconds() -> f64 {
    std::env::var("ONERARRT_HLS_SESSION_TTL_SECONDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_SESSION_TTL_SECONDS)
}

fn remove_on_read() -> bool {
    std::env::var("ONERARRT_HLS_REMOVE_ON_READ")
        .map(|value| matches!(value.as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Direct,
    Transcode,
}

/// Legacy helper kept for callers that only know the container.
pub fn decide(container: &str, client_supports: bool) -> Mode {
    if client_supports && (container == "mp4" || container == "mkv") {
        Mode::Direct
    } else {
        Mode::Transcode
    }
}

/// A client profile from a Jellyfin `DeviceProfile` payload. Only the fields
/// needed for a direct-play decision are parsed.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct DeviceProfile {
    #[serde(rename = "DirectPlayProfiles", default)]
    pub direct_play_profiles: Vec<DirectPlayProfile>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DirectPlayProfile {
    #[serde(rename = "Type", default)]
    pub kind: Option<String>,
    #[serde(rename = "Container", default)]
    pub container: Option<String>,
    #[serde(rename = "VideoCodec", default)]
    pub video_codec: Option<String>,
    #[serde(rename = "AudioCodec", default)]
    pub audio_codec: Option<String>,
}

fn normalize_container(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "matroska" => "mkv".to_string(),
        "m4v" | "mov" => "mp4".to_string(),
        other => other.to_string(),
    }
}

fn normalize_codec(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "h265" => "hevc".to_string(),
        other => other.to_string(),
    }
}

fn list_contains(list: &str, wanted: &str) -> bool {
    list.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .any(|entry| {
            let entry = entry.to_ascii_lowercase();
            entry == "all" || entry == "*" || entry == wanted
        })
}

impl DirectPlayProfile {
    fn matches(&self, container: &str, video_codec: &str, audio_codec: &str) -> bool {
        if let Some(kind) = &self.kind {
            let kind = kind.to_ascii_lowercase();
            if kind != "video" && kind != "audio" {
                return false;
            }
        }
        let container_ok = match &self.container {
            Some(value) if !value.trim().is_empty() => {
                list_contains(value, &normalize_container(container))
            }
            _ => true,
        };
        let video_ok = match &self.video_codec {
            Some(value) if !value.trim().is_empty() => {
                list_contains(value, &normalize_codec(video_codec))
            }
            _ => true,
        };
        let audio_ok = match &self.audio_codec {
            Some(value) if !value.trim().is_empty() => list_contains(value, audio_codec),
            _ => true,
        };
        container_ok && video_ok && audio_ok
    }
}

/// Decide direct play from the file container and codecs plus the client
/// device profile. An absent or empty profile keeps the legacy container
/// decision so older clients still direct play.
pub fn decide_with_profile(
    container: &str,
    video_codec: &str,
    audio_codec: &str,
    profile: Option<&DeviceProfile>,
) -> Mode {
    match profile {
        Some(p) if !p.direct_play_profiles.is_empty() => {
            if p.direct_play_profiles
                .iter()
                .any(|dp| dp.matches(container, video_codec, audio_codec))
            {
                Mode::Direct
            } else {
                Mode::Transcode
            }
        }
        _ => decide(container, true),
    }
}

/// A playback quality cap. `Auto` lets the server pick a safe transcode target;
/// `Source` keeps the source resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quality {
    #[default]
    Auto,
    Source,
    P1080,
    P720,
    P480,
    P360,
}

impl Quality {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "source" | "original" => Self::Source,
            "1080" | "1080p" => Self::P1080,
            "720" | "720p" => Self::P720,
            "480" | "480p" => Self::P480,
            "360" | "360p" => Self::P360,
            _ => Self::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Source => "source",
            Self::P1080 => "1080p",
            Self::P720 => "720p",
            Self::P480 => "480p",
            Self::P360 => "360p",
        }
    }

    /// Height cap passed to `scale=-2:HEIGHT`.
    pub fn max_height(self) -> Option<u32> {
        match self {
            Self::Auto => Some(720),
            Self::Source => None,
            Self::P1080 => Some(1080),
            Self::P720 => Some(720),
            Self::P480 => Some(480),
            Self::P360 => Some(360),
        }
    }

    /// Video bitrate cap in kbit/s. `None` keeps constant-quality encoding.
    pub fn bitrate_kbps(self) -> Option<u32> {
        match self {
            Self::Auto => Some(3000),
            Self::Source => None,
            Self::P1080 => Some(8000),
            Self::P720 => Some(4000),
            Self::P480 => Some(1800),
            Self::P360 => Some(1000),
        }
    }

    pub fn audio_kbps(self) -> u32 {
        match self {
            Self::Source | Self::P1080 => 160,
            Self::P720 => 128,
            Self::P480 | Self::P360 => 96,
            Self::Auto => 128,
        }
    }
}

/// Encoder effort. `Fast` trades compression for lower CPU and quicker
/// segment delivery, `Quality` spends more CPU for a smaller file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Speed {
    Fast,
    #[default]
    Balanced,
    Quality,
}

impl Speed {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "fast" | "veryfast" => Self::Fast,
            "quality" | "slow" | "medium" => Self::Quality,
            _ => Self::Balanced,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Balanced => "balanced",
            Self::Quality => "quality",
        }
    }

    fn x264(self) -> &'static str {
        match self {
            Self::Fast => "veryfast",
            Self::Balanced => "fast",
            Self::Quality => "medium",
        }
    }

    fn nvenc(self) -> &'static str {
        match self {
            Self::Fast => "p1",
            Self::Balanced => "p4",
            Self::Quality => "p6",
        }
    }
}

/// The H.264 encoder in use. `hardware` is true when ffmpeg accepted a
/// hardware encoder during the startup probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncoderChoice {
    pub name: String,
    pub hardware: bool,
}

impl EncoderChoice {
    pub fn software() -> Self {
        Self {
            name: "libx264".to_string(),
            hardware: false,
        }
    }

    pub fn is_hardware(&self) -> bool {
        self.hardware
    }

    /// Hardware acceleration used to decode the input for this encoder.
    pub fn hwaccel(&self) -> crate::media::hwaccel::HwAccel {
        use crate::media::hwaccel::HwAccel;
        match self.name.as_str() {
            "h264_vaapi" => HwAccel::Vaapi,
            "h264_qsv" => HwAccel::Qsv,
            "h264_nvenc" => HwAccel::Nvenc,
            "h264_videotoolbox" => HwAccel::VideoToolbox,
            "h264_amf" => HwAccel::Amf,
            _ => HwAccel::Software,
        }
    }

    /// ffmpeg decode flags for this encoder, empty for software.
    pub fn decode_args(&self) -> Vec<String> {
        if self.hardware {
            crate::media::hwaccel::ffmpeg_hwaccel_args(self.hwaccel())
        } else {
            Vec::new()
        }
    }

    fn video_args(&self, quality: Quality, speed: Speed) -> Vec<String> {
        let mut args = Vec::new();
        let scaling = quality
            .max_height()
            .map(|height| format!("scale=-2:{height}"));
        match self.name.as_str() {
            "h264_vaapi" => {
                args.push("-vaapi_device".into());
                args.push(vaapi_device());
                let filter = match scaling {
                    Some(scale) => format!("{scale},format=nv12,hwupload"),
                    None => "format=nv12,hwupload".into(),
                };
                args.extend(["-vf".into(), filter]);
            }
            _ => {
                if let Some(filter) = scaling {
                    args.extend(["-vf".into(), filter]);
                }
            }
        }
        let bitrate = quality.bitrate_kbps();
        match self.name.as_str() {
            "h264_vaapi" => {
                if let Some(kbps) = bitrate {
                    args.extend([
                        "-b:v".into(),
                        format!("{kbps}k"),
                        "-maxrate".into(),
                        format!("{kbps}k"),
                        "-bufsize".into(),
                        format!("{}k", kbps * 2),
                    ]);
                } else {
                    args.extend(["-qp".into(), "23".into()]);
                }
            }
            "h264_qsv" => {
                args.extend(["-preset".into(), speed.x264().into()]);
                if let Some(kbps) = bitrate {
                    args.extend([
                        "-b:v".into(),
                        format!("{kbps}k"),
                        "-maxrate".into(),
                        format!("{kbps}k"),
                        "-bufsize".into(),
                        format!("{}k", kbps * 2),
                    ]);
                } else {
                    args.extend(["-global_quality".into(), "23".into()]);
                }
                args.extend(["-pix_fmt".into(), "nv12".into()]);
            }
            "h264_nvenc" => {
                args.extend(["-preset".into(), speed.nvenc().into()]);
                if let Some(kbps) = bitrate {
                    args.extend([
                        "-b:v".into(),
                        format!("{kbps}k"),
                        "-maxrate".into(),
                        format!("{kbps}k"),
                        "-bufsize".into(),
                        format!("{}k", kbps * 2),
                    ]);
                } else {
                    args.extend(["-cq".into(), "23".into()]);
                }
                args.extend(["-pix_fmt".into(), "yuv420p".into()]);
            }
            _ => {
                args.extend(["-preset".into(), speed.x264().into()]);
                if let Some(kbps) = bitrate {
                    args.extend([
                        "-b:v".into(),
                        format!("{kbps}k"),
                        "-maxrate".into(),
                        format!("{kbps}k"),
                        "-bufsize".into(),
                        format!("{}k", kbps * 2),
                    ]);
                } else {
                    args.extend(["-crf".into(), "20".into()]);
                }
                args.extend(["-pix_fmt".into(), "yuv420p".into()]);
            }
        }
        args
    }
}

/// Choices saved from Settings > Transcoding. Set, they win over the environment.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TranscodeSettings {
    /// An ffmpeg H.264 encoder name, or empty to pick one automatically.
    pub encoder: String,
    /// VAAPI render node, or empty for the default.
    pub vaapi_device: String,
}

static SAVED: RwLock<TranscodeSettings> = RwLock::new(TranscodeSettings {
    encoder: String::new(),
    vaapi_device: String::new(),
});

/// Use `settings` for sessions started from now on.
pub fn set_transcode_settings(settings: TranscodeSettings) {
    *SAVED.write().unwrap() = settings;
}

pub fn transcode_settings() -> TranscodeSettings {
    SAVED.read().unwrap().clone()
}

fn vaapi_device() -> String {
    let saved = transcode_settings().vaapi_device;
    if !saved.trim().is_empty() {
        return saved;
    }
    std::env::var("ONERARRT_VAAPI_DEVICE").unwrap_or_else(|_| "/dev/dri/renderD128".to_string())
}

fn listed_encoders() -> String {
    Command::new(ffmpeg::program())
        .args(["-hide_banner", "-encoders"])
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}

fn encoder_works(name: &str) -> bool {
    let mut cmd = Command::new(ffmpeg::program());
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=320x240:d=0.2",
        "-frames:v",
        "1",
    ]);
    if name == "h264_vaapi" {
        let device = vaapi_device();
        if !Path::new(&device).exists() {
            return false;
        }
        cmd.args(["-vaapi_device", &device, "-vf", "format=nv12,hwupload"]);
    }
    cmd.args(["-c:v", name, "-f", "null", "-"]);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn probe_encoder() -> EncoderChoice {
    let listed = listed_encoders();
    for candidate in ["h264_vaapi", "h264_qsv", "h264_nvenc"] {
        if listed.contains(candidate) && encoder_works(candidate) {
            tracing::info!(encoder = candidate, "hardware H.264 encoder selected");
            return EncoderChoice {
                name: candidate.to_string(),
                hardware: true,
            };
        }
    }
    tracing::info!(encoder = "libx264", "software H.264 encoder selected");
    EncoderChoice::software()
}

/// Detect the best H.264 encoder once per process and cache the result.
/// A named encoder from `ONERARRT_ENCODER`, or `None` when unset.
pub fn encoder_from_override(value: Option<&str>) -> Option<EncoderChoice> {
    let name = value?.trim();
    if name.is_empty() {
        return None;
    }
    if name == "libx264" || name == "software" {
        return Some(EncoderChoice::software());
    }
    Some(EncoderChoice {
        name: name.to_string(),
        hardware: true,
    })
}

/// The encoder for new sessions: the saved setting, then `ONERARRT_ENCODER`, then the
/// best one that works here.
pub fn detect_encoder() -> EncoderChoice {
    if let Some(choice) = encoder_from_override(Some(&transcode_settings().encoder)) {
        return choice;
    }
    if let Some(choice) = encoder_from_override(std::env::var("ONERARRT_ENCODER").ok().as_deref()) {
        return choice;
    }
    static DETECTED: OnceLock<EncoderChoice> = OnceLock::new();
    DETECTED.get_or_init(probe_encoder).clone()
}

/// Probe the encoder list without using the process cache. Intended for tests.
pub fn probe_encoder_uncached() -> EncoderChoice {
    probe_encoder()
}

fn sanitize_id(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "session".to_string()
    } else {
        cleaned
    }
}

/// Audio and subtitle streams chosen for one session. Stream indexes are absolute
/// ffmpeg indexes, so they survive a remux without renumbering.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrackSelection {
    pub audio: Option<u32>,
    /// Image subtitle stream to burn into the picture. Text subtitles are served as
    /// WebVTT instead and never reach the transcoder.
    pub subtitle: Option<u32>,
}

/// ffmpeg stream mapping for a session: optional burn-in, then video and audio.
fn stream_args(tracks: TrackSelection) -> Vec<String> {
    let mut args = Vec::new();
    match tracks.subtitle {
        // PGS and VobSub carry pictures, so overlay them onto the decoded frames.
        Some(index) => {
            args.push("-filter_complex".into());
            args.push(format!("[0:v:0][0:{index}]overlay"));
            args.push("-map".into());
            args.push("[v]".into());
        }
        None => {
            args.push("-map".into());
            args.push("0:v:0".into());
        }
    }
    match tracks.audio {
        Some(index) => {
            args.push("-map".into());
            args.push(format!("0:{index}"));
        }
        // Keep the first audio stream when the container has one.
        None => {
            args.push("-map".into());
            args.push("0:a:0?".into());
        }
    }
    args
}

/// Everything one session needs beyond its input file.
#[derive(Debug, Clone, Copy, Default)]
pub struct SessionOptions {
    pub quality: Quality,
    pub speed: Speed,
    /// Source seconds where the transcode starts.
    pub start: f64,
    pub tracks: TrackSelection,
    pub strategy: MediaStrategy,
}

/// One live transcode. Dropping it kills ffmpeg and removes the work dir.
#[derive(Debug)]
pub struct TranscodeSession {
    /// Registry key. An item may have several sessions (for example 0 and 3600).
    pub id: String,
    /// The media item this session belongs to.
    pub item_id: String,
    pub work_dir: PathBuf,
    pub child: Option<Child>,
    pid: Option<u32>,
    encoder: EncoderChoice,
    quality: Quality,
    speed: Speed,
    #[allow(dead_code)]
    paused: bool,
    start_seconds: f64,
    tracks: TrackSelection,
    strategy: MediaStrategy,
    last_seen: std::time::Instant,
}

impl TranscodeSession {
    /// Build a session inside an existing work dir. Use [`Self::with_base`] to
    /// create a unique dir under a base directory.
    pub fn new(id: String, work_dir: PathBuf) -> Self {
        Self::new_with_encoder(id, work_dir, detect_encoder())
    }

    /// Build a session that uses a specific encoder. Tests use this to force
    /// software encoding when hardware may be present.
    pub fn new_with_encoder(id: String, work_dir: PathBuf, encoder: EncoderChoice) -> Self {
        Self {
            item_id: id.clone(),
            id,
            work_dir,
            child: None,
            pid: None,
            encoder,
            quality: Quality::Auto,
            speed: Speed::Balanced,
            paused: false,
            start_seconds: 0.0,
            tracks: TrackSelection::default(),
            strategy: MediaStrategy::default(),
            last_seen: std::time::Instant::now(),
        }
    }

    /// Create a unique work dir under `base` and build a session for it.
    pub fn with_base(id: impl Into<String>, base: &Path) -> Result<Self, Error> {
        Self::with_base_encoder(id, base, detect_encoder())
    }

    /// Like [`Self::with_base`] but with an explicit encoder.
    pub fn with_base_encoder(
        id: impl Into<String>,
        base: &Path,
        encoder: EncoderChoice,
    ) -> Result<Self, Error> {
        let id = id.into();
        std::fs::create_dir_all(base)?;
        let dir = base.join(format!("{}-{}", sanitize_id(&id), Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir)?;
        Ok(Self::new_with_encoder(id, dir, encoder))
    }

    pub fn quality(&self) -> Quality {
        self.quality
    }

    pub fn set_item_id(&mut self, item_id: impl Into<String>) {
        self.item_id = item_id.into();
    }

    pub fn touch(&mut self) {
        self.last_seen = std::time::Instant::now();
    }

    pub fn last_seen(&self) -> std::time::Instant {
        self.last_seen
    }

    pub fn speed(&self) -> Speed {
        self.speed
    }

    pub fn tracks(&self) -> TrackSelection {
        self.tracks
    }

    pub fn strategy(&self) -> MediaStrategy {
        self.strategy
    }

    pub fn start_seconds(&self) -> f64 {
        self.start_seconds
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// Suspend or resume ffmpeg without losing its buffered work. Used to keep the encoder a
    /// bounded distance ahead of the client.
    pub fn set_paused(&mut self, paused: bool) {
        #[cfg(unix)]
        if self.paused != paused {
            if let Some(pid) = self.pid {
                let signal = if paused { "-STOP" } else { "-CONT" };
                let _ = std::process::Command::new("kill")
                    .arg(signal)
                    .arg(pid.to_string())
                    .status();
            }
            self.paused = paused;
        }
        #[cfg(not(unix))]
        let _ = paused;
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn encoder(&self) -> &EncoderChoice {
        &self.encoder
    }

    pub fn playlist_path(&self) -> PathBuf {
        self.work_dir.join("master.m3u8")
    }

    /// Path of one segment inside this session's work dir.
    pub fn segment_file(&self, segment: &str) -> PathBuf {
        self.work_dir.join(segment)
    }

    pub fn playlist_exists(&self) -> bool {
        self.playlist_path().exists()
    }

    /// True while the ffmpeg child has not exited.
    #[allow(dead_code)]
    pub fn is_running(&mut self) -> bool {
        match self.child.as_mut() {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => false,
        }
    }

    pub fn has_child(&self) -> bool {
        self.child.is_some()
    }

    /// Spawn ffmpeg to write an HLS playlist into the work dir.
    pub fn start_hls(&mut self, input: &str) -> Result<(), Error> {
        self.start_hls_with_options(input, Quality::Auto, Speed::Balanced)
    }

    /// Spawn ffmpeg with an explicit quality cap and encoder effort.
    pub fn start_hls_with_options(
        &mut self,
        input: &str,
        quality: Quality,
        speed: Speed,
    ) -> Result<(), Error> {
        self.start_hls_at(input, quality, speed, 0.0)
    }

    /// Spawn ffmpeg from `start_seconds` in the source. Seeking before the input is fast
    /// enough for a scrub; the new session's playlist starts at its own zero.
    pub fn start_hls_at(
        &mut self,
        input: &str,
        quality: Quality,
        speed: Speed,
        start_seconds: f64,
    ) -> Result<(), Error> {
        self.start_hls_at_tracks(
            input,
            SessionOptions {
                quality,
                speed,
                start: start_seconds,
                ..Default::default()
            },
        )
    }

    /// Spawn ffmpeg for one audio track, optionally burning an image subtitle stream in.
    pub fn start_hls_at_tracks(
        &mut self,
        input: &str,
        options: SessionOptions,
    ) -> Result<(), Error> {
        let SessionOptions {
            quality,
            speed,
            start,
            tracks,
            strategy,
        } = options;
        self.tracks = tracks;
        self.strategy = strategy;
        self.quality = quality;
        self.speed = speed;
        self.start_seconds = start.max(0.0);
        self.touch();
        // Absolute outputs: a remote ffmpeg (rrffmpeg) maps paths but not the working dir.
        let dir = std::path::absolute(&self.work_dir).unwrap_or_else(|_| self.work_dir.clone());
        let mut command = Command::new(ffmpeg::program());
        command
            .current_dir(&self.work_dir)
            .args(["-hide_banner", "-loglevel", "error", "-y"]);
        if self.start_seconds > 0.0 {
            command.args(["-ss", &format!("{:.3}", self.start_seconds)]);
        }
        command
            .args(self.encoder.decode_args())
            .args(["-i", input])
            .args(stream_args(tracks));
        if strategy.copy_video {
            command.args(["-c:v", "copy"]);
        } else {
            if strategy.tone_map {
                command.args([
                    "-vf",
                    "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,                     tonemap=hable,zscale=t=bt709:m=bt709:r=tv,format=yuv420p",
                ]);
            }
            command
                .args(["-c:v"])
                .arg(&self.encoder.name)
                .args(self.encoder.video_args(quality, speed));
        }
        if strategy.copy_audio {
            command.args(["-c:a", "copy"]);
        } else {
            command.args([
                "-c:a",
                "aac",
                "-b:a",
                &format!("{}k", quality.audio_kbps()),
                "-ac",
                "2",
            ]);
        }
        command
            .args(["-f", "hls", "-hls_time"])
            .arg(HLS_SEGMENT_SECONDS.to_string())
            .args([
                "-hls_playlist_type",
                // `vod` only writes the playlist when ffmpeg exits, so the
                // first request would wait for the whole movie. `event` writes
                // the playlist as segments appear and still ends it with
                // #EXT-X-ENDLIST when ffmpeg finishes.
                "event",
                "-hls_segment_type",
                "fmp4",
                "-hls_flags",
                // Segments are renamed into place only when complete, so a client never
                // downloads a partially written file. fMP4 carries the init segment the
                // MSE player appends; native HLS support is no longer required.
                "independent_segments+temp_file",
                "-hls_segment_filename",
            ])
            .arg(dir.join("seg_%05d.m4s"))
            .arg(dir.join("master.m3u8"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let child = command
            .spawn()
            .map_err(|e| Error::Other(format!("failed to start ffmpeg for '{}': {e}", self.id)))?;
        self.pid = Some(child.id());
        tracing::info!(
            session = %self.id,
            pid = child.id(),
            encoder = %self.encoder.name,
            dir = %self.work_dir.display(),
            "transcode started"
        );
        self.child = Some(child);
        Ok(())
    }

    /// Kill ffmpeg, reap it, and remove the work dir. Safe to call twice.
    pub fn cleanup(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.pid = None;
        if self.work_dir.exists() {
            let _ = std::fs::remove_dir_all(&self.work_dir);
        }
    }
}

impl Drop for TranscodeSession {
    fn drop(&mut self) {
        self.cleanup();
    }
}

/// Shared map of live sessions keyed by a stable id (item id or play session).
pub type Registry = Arc<Mutex<HashMap<String, TranscodeSession>>>;

/// Create an empty registry. Stale work dirs are removed once at server
/// startup by [`cleanup_stale_dirs`], not here, so parallel tests and multiple
/// services in one process never delete each other's live sessions.
pub fn new_registry() -> Registry {
    let registry: Registry = Arc::new(Mutex::new(HashMap::new()));
    cleanup_all(&registry);
    registry
}

/// Base directory for new work dirs. Override with `ONERARRT_TRANSCODE_DIR`.
pub fn transcode_base() -> PathBuf {
    std::env::var("ONERARRT_TRANSCODE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(DEFAULT_TRANSCODE_BASE))
}

/// Remove every leftover work dir under `base`, leaving the base itself and the
/// `subtitles` and [`PREVIEW_DIR`] dirs. Converted WebVTT files and preview clips survive a
/// restart; subtitles re-check the source mtime when read. Clips cut under an older
/// [`PREVIEW_DIR`] name go, so a change of cut replaces them.
pub fn cleanup_stale_dirs(base: PathBuf) {
    let Ok(entries) = std::fs::read_dir(&base) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let keep = path
            .file_name()
            .is_some_and(|name| name == "subtitles" || name == PREVIEW_DIR);
        if path.is_dir() && !keep {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

/// Length of a hover preview clip, in seconds.
pub const PREVIEW_SECONDS: f64 = 20.0;

/// The dir under the transcode base that keeps preview clips. Name it after the cut, so a
/// new cut ([`preview_start`], the quality) drops the old clips at the next start.
pub const PREVIEW_DIR: &str = "previews-720p-early";

/// Where `input`'s preview clip starts: a tenth of the way in, past most cold opens and
/// opening credits but before the story turns, so a preview spoils nothing.
pub fn preview_start(duration: Option<f64>) -> f64 {
    duration.map_or(0.0, |d| (d / 10.0).max(0.0))
}

/// Cut `input`'s hover preview into `out`: [`PREVIEW_SECONDS`] from `start`, 720p H.264
/// with the detected encoder, no audio, `faststart` so a browser plays it while it loads.
/// Writes a sibling temp file and renames it, so a reader never sees half a clip.
pub fn cut_preview(input: &str, out: &Path, start: f64) -> Result<(), Error> {
    let encoder = detect_encoder();
    let tmp = out.with_extension("part.mp4");
    let status = Command::new(ffmpeg::program())
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-ss", &format!("{start:.3}")])
        .args(encoder.decode_args())
        .args(["-i", input, "-t", &PREVIEW_SECONDS.to_string()])
        .args(["-map", "0:v:0", "-an", "-sn", "-c:v"])
        .arg(&encoder.name)
        // 720p: sharp across the hero, and the browser still holds 60 fps while it plays.
        .args(encoder.video_args(Quality::P720, Speed::Fast))
        .args(["-movflags", "+faststart", "-f", "mp4"])
        .arg(&tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| Error::Other(format!("failed to start ffmpeg for a preview: {e}")))?;
    if !status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(Error::Other(format!("preview cut failed: {status}")));
    }
    std::fs::rename(&tmp, out).map_err(|e| Error::Other(format!("preview save failed: {e}")))
}

/// Kill and remove every session in the registry. Call on server startup.
pub fn cleanup_all(registry: &Registry) {
    let Ok(mut map) = registry.lock() else {
        return;
    };
    for (_, mut session) in map.drain() {
        session.cleanup();
    }
}

/// Remove one session from the registry, cleaning it up first.
pub fn remove_session(registry: &Registry, id: &str) {
    let Ok(mut map) = registry.lock() else {
        return;
    };
    if let Some(mut session) = map.remove(id) {
        session.cleanup();
    }
}

/// The facts a playback decision needs, probed once and cached until the file
/// changes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProbeSummary {
    pub container: String,
    pub video_codec: String,
    pub audio_codec: String,
    pub duration_seconds: f64,
    pub width: u32,
    pub height: u32,
    /// High dynamic range source that needs tone mapping for a standard display.
    pub hdr: bool,
}

/// What the browser says it can decode. The web UI fills this from MediaSource
/// capability checks; API clients that omit it get the baseline profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct ClientProfile {
    #[serde(default = "yes")]
    pub h264: bool,
    #[serde(default = "yes")]
    pub aac: bool,
    #[serde(default = "yes")]
    pub mp4: bool,
    #[serde(default)]
    pub hdr: bool,
}

fn yes() -> bool {
    true
}

impl Default for ClientProfile {
    fn default() -> Self {
        Self {
            h264: true,
            aac: true,
            mp4: true,
            hdr: false,
        }
    }
}

/// How the transcoder should handle each stream.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MediaStrategy {
    /// Copy compressed video instead of encoding it (remux).
    pub copy_video: bool,
    /// Copy compressed audio instead of encoding it.
    pub copy_audio: bool,
    /// Apply an HDR to SDR tone map while encoding.
    pub tone_map: bool,
}

/// Pick direct play, a remux, an audio-only encode or a full transcode.
pub fn choose_strategy(
    summary: &ProbeSummary,
    quality: Quality,
    client: &ClientProfile,
) -> (PlaybackMode, MediaStrategy) {
    let capped = matches!(
        quality,
        Quality::P1080 | Quality::P720 | Quality::P480 | Quality::P360
    );
    let container_ok = client.mp4 && matches!(summary.container.as_str(), "mp4" | "m4v" | "mov");
    let video_ok = client.h264 && summary.video_codec == "h264";
    let audio_ok = summary.audio_codec.is_empty()
        || (client.aac && matches!(summary.audio_codec.as_str(), "aac" | "mp3"));
    if !capped && container_ok && video_ok && audio_ok {
        return (PlaybackMode::Direct, MediaStrategy::default());
    }
    // HDR cannot be copied to a standard display: the picture must be tone mapped.
    let copy_video = video_ok && !capped && !(summary.hdr && !client.hdr);
    let strategy = MediaStrategy {
        copy_video,
        copy_audio: audio_ok,
        tone_map: !copy_video && summary.hdr && !client.hdr && tone_map_available(),
    };
    (PlaybackMode::Transcode, strategy)
}

fn tone_map_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        std::process::Command::new(ffmpeg::program())
            .args(["-hide_banner", "-filters"])
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).contains(" zscale "))
            .unwrap_or(false)
    })
}

/// What the server tells a client to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackMode {
    Direct,
    Transcode,
}

impl PlaybackMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Transcode => "transcode",
        }
    }
}

/// A resolved playback decision.
#[derive(Debug, Clone)]
pub struct PlaybackPlan {
    pub mode: PlaybackMode,
    pub quality: Quality,
    pub speed: Speed,
    pub summary: ProbeSummary,
    pub strategy: MediaStrategy,
}

impl PlaybackPlan {
    /// Browsers play these containers and codecs without a transcode.
    pub fn direct_capable(&self) -> bool {
        matches!(
            self.summary.container.as_str(),
            "mp4" | "m4v" | "mov" | "webm"
        ) && matches!(
            self.summary.video_codec.as_str(),
            "h264" | "vp8" | "vp9" | "av1"
        ) && matches!(
            self.summary.audio_codec.as_str(),
            "aac" | "mp3" | "opus" | "vorbis" | "flac" | ""
        )
    }
}

#[derive(Clone)]
struct CachedProbe {
    fingerprint: (u64, u64),
    summary: ProbeSummary,
}

/// Playback decisions plus the live HLS sessions for the API.
///
/// The registry key is the media item id, so one item never runs two ffmpeg
/// processes behind the UI's back. Changing quality stops the old session.
pub struct PlaybackService {
    registry: Registry,
    probes: Mutex<HashMap<String, CachedProbe>>,
    /// The client's last requested segment start, per item. The pacing task compares it with
    /// the encoded duration so ffmpeg never runs far ahead of the viewer.
    playheads: Arc<Mutex<HashMap<String, f64>>>,
}

impl Default for PlaybackService {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaybackService {
    pub fn new() -> Self {
        let registry = new_registry();
        let playheads: Arc<Mutex<HashMap<String, f64>>> = Arc::new(Mutex::new(HashMap::new()));
        spawn_pacing(Arc::downgrade(&registry), Arc::downgrade(&playheads));
        Self {
            registry,
            probes: Mutex::new(HashMap::new()),
            playheads,
        }
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// Probe a file, reusing the cached result when size and mtime match.
    pub fn probe(&self, path: &str) -> ProbeSummary {
        let fingerprint = std::fs::metadata(path)
            .ok()
            .and_then(|metadata| {
                let modified = metadata.modified().ok()?;
                let epoch = modified
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()?
                    .as_secs();
                Some((epoch, metadata.len()))
            })
            .unwrap_or((0, 0));
        if let Ok(cache) = self.probes.lock()
            && let Some(cached) = cache.get(path)
            && cached.fingerprint == fingerprint
        {
            return cached.summary.clone();
        }
        let summary = probe_file(path);
        if let Ok(mut cache) = self.probes.lock() {
            cache.insert(
                path.to_string(),
                CachedProbe {
                    fingerprint,
                    summary: summary.clone(),
                },
            );
        }
        summary
    }

    /// Resolve the mode for a request. An explicit `mode` wins; `auto` uses
    /// the browser-safe allowlist.
    pub fn plan(
        &self,
        path: &str,
        mode: Option<&str>,
        quality: Quality,
        speed: Speed,
    ) -> PlaybackPlan {
        self.plan_with_client(path, mode, quality, speed, &ClientProfile::default())
    }

    /// Resolve direct play, remux, audio-only encode or a full transcode for one
    /// browser profile.
    pub fn plan_with_client(
        &self,
        path: &str,
        mode: Option<&str>,
        quality: Quality,
        speed: Speed,
        client: &ClientProfile,
    ) -> PlaybackPlan {
        let summary = self.probe(path);
        let (decided, strategy) = choose_strategy(&summary, quality, client);
        let mode = match mode.map(str::trim) {
            Some("direct" | "direct-play" | "directplay") => PlaybackMode::Direct,
            Some("transcode" | "hls") => PlaybackMode::Transcode,
            _ => decided,
        };
        PlaybackPlan {
            mode,
            quality,
            speed,
            summary,
            strategy,
        }
    }

    pub fn session_ready_playlist(&self, session_id: &str, nonce: Option<&str>) -> Option<String> {
        let registry = self.registry.lock().ok()?;
        let session = registry.get(session_id)?;
        Self::rendered_playlist(session, nonce)
    }

    fn rendered_playlist(session: &TranscodeSession, nonce: Option<&str>) -> Option<String> {
        let text = std::fs::read_to_string(session.playlist_path()).ok()?;
        let suffix = nonce.map(|nonce| format!("?session={nonce}"));
        let tagged = |uri: &str| match &suffix {
            Some(suffix) => format!("{uri}{suffix}"),
            None => uri.to_string(),
        };
        let mut out = String::with_capacity(text.len());
        let mut pending: Option<&str> = None;
        for line in text.lines() {
            let trimmed = line.trim();
            if let Some(extinf) = pending.take() {
                if !trimmed.starts_with('#') && session.segment_file(trimmed).is_file() {
                    out.push_str(extinf);
                    out.push('\n');
                    out.push_str(&tagged(trimmed));
                    out.push('\n');
                }
                continue;
            }
            if trimmed.starts_with("#EXTINF") {
                pending = Some(line);
            } else if let Some(rest) = trimmed.strip_prefix("#EXT-X-MAP:URI=\"") {
                if let Some((name, _)) = rest.split_once('"')
                    && session.segment_file(name).is_file()
                {
                    out.push_str(&format!("#EXT-X-MAP:URI=\"{}\"\n", tagged(name)));
                }
            } else {
                out.push_str(line);
                out.push('\n');
            }
        }
        Some(out)
    }

    fn playlist_seconds(playlist: &str) -> f64 {
        playlist
            .lines()
            .filter_map(|line| line.strip_prefix("#EXTINF:"))
            .filter_map(|value| value.trim_end_matches(',').trim().parse::<f64>().ok())
            .sum()
    }

    /// Seconds of media whose segments are complete, for the player's buffer indicator.
    pub fn encoded_seconds(&self, id: &str) -> f64 {
        let Ok(registry) = self.registry.lock() else {
            return 0.0;
        };
        let Some(session) = registry
            .values()
            .filter(|session| session.item_id == id)
            .max_by_key(|session| session.last_seen())
        else {
            return 0.0;
        };
        Self::rendered_playlist(session, None)
            .map(|playlist| Self::playlist_seconds(&playlist))
            .unwrap_or(0.0)
    }

    pub fn session_encoded_seconds(&self, session_id: &str) -> f64 {
        let Ok(registry) = self.registry.lock() else {
            return 0.0;
        };
        let Some(session) = registry.get(session_id) else {
            return 0.0;
        };
        Self::rendered_playlist(session, None)
            .map(|playlist| Self::playlist_seconds(&playlist))
            .unwrap_or(0.0)
    }

    pub fn session_start(&self, session_id: &str) -> Option<f64> {
        self.registry
            .lock()
            .ok()?
            .get(session_id)
            .map(TranscodeSession::start_seconds)
    }

    pub fn session_touch(&self, session_id: &str) {
        if let Ok(mut registry) = self.registry.lock()
            && let Some(session) = registry.get_mut(session_id)
        {
            session.touch();
        }
    }

    /// Encoded seconds only when the live session starts at `start`. A playback-info request
    /// for a different seek target must not report the old session's buffer.
    pub fn encoded_seconds_at(&self, id: &str, start: f64) -> f64 {
        let Ok(registry) = self.registry.lock() else {
            return 0.0;
        };
        let Some(session) = registry
            .values()
            .filter(|session| session.item_id == id)
            .find(|session| (session.start_seconds() - start).abs() < 0.5)
        else {
            return 0.0;
        };
        Self::rendered_playlist(session, None)
            .map(|playlist| Self::playlist_seconds(&playlist))
            .unwrap_or(0.0)
    }

    /// A playlist is ready to serve once its first media segment is complete. ffmpeg adds the
    /// segment entry before it finishes writing the file; `temp_file` renames the file into place.
    fn playlist_ready(path: &std::path::Path) -> bool {
        let Ok(playlist) = std::fs::read_to_string(path) else {
            return false;
        };
        let Some(dir) = path.parent() else {
            return false;
        };
        // Retention deletes old segments, so the first entry may be gone while the session
        // is still healthy. Any complete segment means the playlist can be served.
        playlist
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#') && line.ends_with(".m4s"))
            .any(|segment| dir.join(segment).is_file())
    }

    /// The newest live session for an item, for the legacy item-based routes.
    fn item_session_id(&self, item_id: &str) -> Option<String> {
        let registry = self.registry.lock().ok()?;
        registry
            .values()
            .filter(|session| session.item_id == item_id)
            .max_by_key(|session| session.last_seen())
            .map(|session| session.id.clone())
    }

    fn matching_item_session_id(&self, item_id: &str, options: SessionOptions) -> Option<String> {
        let mut registry = self.registry.lock().ok()?;
        let mut best: Option<(String, std::time::Instant)> = None;
        for session in registry.values_mut() {
            let matches = session.item_id == item_id
                && session.quality() == options.quality
                && session.speed() == options.speed
                && (session.start_seconds() - options.start).abs() < 0.5
                && session.tracks() == options.tracks
                && session.strategy() == options.strategy
                && (session.playlist_exists() || session.is_running());
            if !matches {
                continue;
            }
            let seen = session.last_seen();
            if best.as_ref().is_none_or(|(_, current)| seen > *current) {
                best = Some((session.id.clone(), seen));
            }
        }
        best.map(|(id, _)| id)
    }

    fn session_playlist_path(&self, session_id: &str) -> Option<PathBuf> {
        let registry = self.registry.lock().ok()?;
        registry
            .get(session_id)
            .map(TranscodeSession::playlist_path)
    }

    fn session_is_running(&self, session_id: &str) -> bool {
        self.registry
            .lock()
            .ok()
            .and_then(|mut registry| {
                registry
                    .get_mut(session_id)
                    .map(TranscodeSession::is_running)
            })
            .unwrap_or(false)
    }

    /// Start or reuse the HLS session for `id`, then wait for ffmpeg to write
    /// the playlist. Returns the playlist path.
    pub async fn hls_playlist(
        &self,
        id: &str,
        input: &str,
        quality: Quality,
        speed: Speed,
        start: f64,
    ) -> Result<String, Error> {
        let session_id = self.ensure_hls(
            id,
            input,
            SessionOptions {
                quality,
                speed,
                start,
                ..Default::default()
            },
        )?;
        self.wait_playlist(&session_id).await?;
        Ok(session_id)
    }

    /// Wait for a session's first complete segment, then return its playlist path.
    pub async fn wait_playlist(&self, session_id: &str) -> Result<PathBuf, Error> {
        // ponytail: 30 s fixed; a remote ffmpeg (rrffmpeg over SFTP) needs ~20 s for its first segment.
        for attempt in 0..300 {
            if let Some(path) = self.session_playlist_path(session_id)
                && Self::playlist_ready(&path)
            {
                return Ok(path);
            }
            if attempt % 5 == 4 && !self.session_is_running(session_id) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        Err(Error::Other(format!(
            "transcode for '{session_id}' did not produce a playlist"
        )))
    }

    fn ensure_hls(
        &self,
        item_id: &str,
        input: &str,
        options: SessionOptions,
    ) -> Result<String, Error> {
        if let Some(session_id) = self.matching_item_session_id(item_id, options) {
            if let Ok(mut registry) = self.registry.lock()
                && let Some(session) = registry.get_mut(&session_id)
            {
                session.touch();
            }
            return Ok(session_id);
        }
        let session_id = Uuid::new_v4().simple().to_string();
        let base = transcode_base();
        let mut session = TranscodeSession::with_base(&session_id, &base)?;
        session.set_item_id(item_id);
        session.start_hls_at_tracks(input, options)?;
        let mut registry = self
            .registry
            .lock()
            .map_err(|_| Error::Other("transcode registry is poisoned".into()))?;
        // Bound one item's concurrent sessions; drop the least recently used.
        let mut item_sessions: Vec<_> = registry
            .values()
            .filter(|session| session.item_id == item_id)
            .map(|session| (session.id.clone(), session.last_seen()))
            .collect();
        if item_sessions.len() >= MAX_SESSIONS_PER_ITEM {
            item_sessions.sort_by_key(|(_, seen)| *seen);
            let remove = item_sessions.len() - MAX_SESSIONS_PER_ITEM + 1;
            for (stale, _) in item_sessions.into_iter().take(remove) {
                if let Some(mut session) = registry.remove(&stale) {
                    session.cleanup();
                }
            }
        }
        registry.insert(session_id.clone(), session);
        Ok(session_id)
    }

    /// Create or reuse an explicit playback session. The registry key is the returned id, so
    /// an item can have a session at 0 and another at 3600 at the same time.
    pub fn create_session(
        &self,
        item_id: &str,
        input: &str,
        quality: Quality,
        speed: Speed,
        start: f64,
    ) -> Result<String, Error> {
        self.ensure_hls(
            item_id,
            input,
            SessionOptions {
                quality,
                speed,
                start,
                ..Default::default()
            },
        )
    }

    /// Like [`Self::create_session`], but pins the audio track and may burn in an image
    /// subtitle stream.
    pub fn create_session_with_tracks(
        &self,
        item_id: &str,
        input: &str,
        options: SessionOptions,
    ) -> Result<String, Error> {
        self.ensure_hls(item_id, input, options)
    }

    fn playlist_path(&self, item_id: &str) -> Option<PathBuf> {
        let session_id = self.item_session_id(item_id)?;
        self.session_playlist_path(&session_id)
    }

    #[allow(dead_code)]
    fn is_running(&self, item_id: &str) -> bool {
        self.item_session_id(item_id)
            .is_some_and(|session_id| self.session_is_running(&session_id))
    }

    pub fn playlist_exists(&self, item_id: &str) -> bool {
        self.playlist_path(item_id)
            .is_some_and(|path| path.exists())
    }

    /// Resolve a segment name to a file inside the newest item session's work dir.
    pub fn segment_path(&self, item_id: &str, segment: &str) -> Option<PathBuf> {
        let session_id = self.item_session_id(item_id)?;
        self.session_segment_path(&session_id, segment)
    }

    pub fn session_segment_path(&self, session_id: &str, segment: &str) -> Option<PathBuf> {
        if segment.is_empty()
            || segment.contains("..")
            || segment.contains('/')
            || segment.contains('\\')
        {
            return None;
        }
        let registry = self.registry.lock().ok()?;
        registry
            .get(session_id)
            .map(|session| session.segment_file(segment))
    }

    /// Stop every session for an item (legacy route).
    pub fn stop(&self, item_id: &str) {
        let Ok(mut registry) = self.registry.lock() else {
            return;
        };
        let ids: Vec<_> = registry
            .values()
            .filter(|session| session.item_id == item_id)
            .map(|session| session.id.clone())
            .collect();
        for id in ids {
            if let Some(mut session) = registry.remove(&id) {
                session.cleanup();
            }
        }
    }

    pub fn session_stop(&self, session_id: &str) {
        remove_session(&self.registry, session_id);
    }

    pub fn active_sessions(&self) -> usize {
        self.registry
            .lock()
            .map(|registry| registry.len())
            .unwrap_or(0)
    }

    /// Record the client's playback position for the newest item session.
    pub fn note_position(&self, item_id: &str, seconds: f64) {
        if let Some(session_id) = self.item_session_id(item_id) {
            self.note_session_position(&session_id, seconds);
        }
    }

    pub fn note_session_position(&self, session_id: &str, seconds: f64) {
        if let Ok(mut heads) = self.playheads.lock() {
            heads.insert(session_id.to_string(), seconds.max(0.0));
        }
        if let Ok(mut registry) = self.registry.lock()
            && let Some(session) = registry.get_mut(session_id)
        {
            session.touch();
            if session.paused() {
                session.set_paused(false);
            }
        }
    }

    /// Record that a client requested a segment. This only wakes a paused encoder; the pacing
    /// playhead comes from the player's reported position.
    pub fn note_segment(&self, item_id: &str, _segment: &str) {
        if let Some(session_id) = self.item_session_id(item_id) {
            self.note_session_segment(&session_id);
        }
    }

    pub fn note_session_segment(&self, session_id: &str) {
        if let Ok(mut registry) = self.registry.lock()
            && let Some(session) = registry.get_mut(session_id)
        {
            session.touch();
            if session.paused() {
                session.set_paused(false);
            }
        }
    }

    fn segment_start(session: &TranscodeSession, segment: &str) -> Option<f64> {
        Self::segment_entries(session)
            .into_iter()
            .find(|(name, _)| name == segment)
            .map(|(_, start)| start)
    }

    fn segment_entries(session: &TranscodeSession) -> Vec<(String, f64)> {
        let Ok(playlist) = std::fs::read_to_string(session.playlist_path()) else {
            return Vec::new();
        };
        let mut start = 0.0;
        let mut pending: Option<f64> = None;
        let mut entries = Vec::new();
        for line in playlist.lines() {
            let trimmed = line.trim();
            if let Some(duration) = pending.take() {
                if !trimmed.starts_with('#') {
                    entries.push((trimmed.to_string(), start));
                    start += duration;
                }
                continue;
            }
            if let Some(value) = trimmed.strip_prefix("#EXTINF:") {
                pending = value.trim_end_matches(',').trim().parse().ok();
            }
        }
        entries
    }

    /// Opt-in: delete a segment after a client has read it, once it is outside the history
    /// window. On Unix an open response keeps the inode alive until the read finishes.
    pub fn remove_after_read(&self, item_id: &str, segment: &str) {
        if let Some(session_id) = self.item_session_id(item_id) {
            self.remove_session_after_read(&session_id, segment);
        }
    }

    pub fn remove_session_after_read(&self, session_id: &str, segment: &str) {
        if !remove_on_read() {
            return;
        }
        let Ok(registry) = self.registry.lock() else {
            return;
        };
        let Some(session) = registry.get(session_id) else {
            return;
        };
        let playhead = self
            .playheads
            .lock()
            .ok()
            .and_then(|heads| heads.get(session_id).copied())
            .unwrap_or(session.start_seconds())
            - session.start_seconds();
        if playhead <= retention_seconds() {
            return;
        }
        if let Some(start) = Self::segment_start(session, segment)
            && start + 10.0 < playhead - retention_seconds()
        {
            let _ = std::fs::remove_file(session.segment_file(segment));
        }
    }
}

/// Keep every live transcode within a bounded lead of its client. `SIGSTOP`/`SIGCONT` leaves
/// ffmpeg's encoder state and already-written files untouched.
fn spawn_pacing(
    registry: Weak<Mutex<HashMap<String, TranscodeSession>>>,
    playheads: Weak<Mutex<HashMap<String, f64>>>,
) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    handle.spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            let (Some(registry), Some(playheads)) = (registry.upgrade(), playheads.upgrade())
            else {
                break;
            };
            let Ok(mut sessions) = registry.lock() else {
                continue;
            };
            // Reap finished ffmpeg: a zombie keeps its pid alive, and rrffmpeg holds
            // the remote host's slot for as long as that pid exists.
            for session in sessions.values_mut() {
                session.is_running();
            }
            let ttl = session_ttl_seconds();
            let expired: Vec<String> = sessions
                .iter()
                .filter(|(_, session)| session.last_seen().elapsed().as_secs_f64() > ttl)
                .map(|(id, _)| id.clone())
                .collect();
            for id in expired {
                if let Some(mut session) = sessions.remove(&id) {
                    session.cleanup();
                }
            }
            let heads = playheads.lock().ok();
            let retention = retention_seconds();
            for (id, session) in sessions.iter_mut() {
                let encoded = PlaybackService::rendered_playlist(session, None)
                    .map(|playlist| PlaybackService::playlist_seconds(&playlist))
                    .unwrap_or(0.0);
                let playhead = heads
                    .as_ref()
                    .and_then(|heads| heads.get(id).copied())
                    .unwrap_or(session.start_seconds())
                    - session.start_seconds();
                let playhead = playhead.max(0.0);
                if playhead > retention {
                    for (name, start) in PlaybackService::segment_entries(session) {
                        if start + 10.0 < playhead - retention {
                            let _ = std::fs::remove_file(session.segment_file(&name));
                        }
                    }
                }
                if session.paused() {
                    if encoded < playhead + HLS_LOW_WATER_SECONDS {
                        session.set_paused(false);
                    }
                } else if encoded > playhead + HLS_LEAD_SECONDS {
                    session.set_paused(true);
                }
            }
        }
    });
}

fn probe_file(path: &str) -> ProbeSummary {
    let container = Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut summary = ProbeSummary {
        container,
        ..Default::default()
    };
    let Ok(probe) = ffprobe::probe(path) else {
        return summary;
    };
    summary.duration_seconds = probe
        .format
        .duration
        .as_deref()
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(0.0);
    for stream in &probe.streams {
        match stream.codec_type.as_deref() {
            Some("video") if summary.video_codec.is_empty() => {
                summary.video_codec = stream.codec_name.clone().unwrap_or_default();
                summary.width = stream.width.unwrap_or(0);
                summary.height = stream.height.unwrap_or(0);
                summary.hdr = matches!(
                    stream.color_transfer.as_deref(),
                    Some("smpte2084" | "arib-std-b67")
                );
            }
            Some("audio") if summary.audio_codec.is_empty() => {
                summary.audio_codec = stream.codec_name.clone().unwrap_or_default();
            }
            _ => {}
        }
    }
    summary
}

#[cfg(test)]
mod track_args {
    use super::{TrackSelection, stream_args};

    #[test]
    fn maps_the_first_audio_stream_by_default() {
        let args = stream_args(TrackSelection::default());
        assert_eq!(args, ["-map", "0:v:0", "-map", "0:a:0?"]);
    }

    #[test]
    fn maps_a_chosen_audio_stream() {
        let args = stream_args(TrackSelection {
            audio: Some(3),
            subtitle: None,
        });
        assert_eq!(args, ["-map", "0:v:0", "-map", "0:3"]);
    }

    #[test]
    fn burns_an_image_subtitle_into_the_video() {
        let args = stream_args(TrackSelection {
            audio: Some(2),
            subtitle: Some(4),
        });
        assert_eq!(
            args,
            [
                "-filter_complex",
                "[0:v:0][0:4]overlay",
                "-map",
                "[v]",
                "-map",
                "0:2"
            ]
        );
    }
}

#[cfg(test)]
mod strategy_tests {
    use super::{
        ClientProfile, MediaStrategy, PlaybackMode, ProbeSummary, Quality, choose_strategy,
    };

    fn summary(container: &str, video: &str, audio: &str) -> ProbeSummary {
        ProbeSummary {
            container: container.into(),
            video_codec: video.into(),
            audio_codec: audio.into(),
            ..Default::default()
        }
    }

    #[test]
    fn direct_play_for_mp4_with_supported_codecs() {
        let (mode, strategy) = choose_strategy(
            &summary("mp4", "h264", "aac"),
            Quality::Auto,
            &ClientProfile::default(),
        );
        assert_eq!(mode, PlaybackMode::Direct);
        assert_eq!(strategy, MediaStrategy::default());
    }

    #[test]
    fn remuxes_h264_mkv() {
        let (mode, strategy) = choose_strategy(
            &summary("mkv", "h264", "aac"),
            Quality::Auto,
            &ClientProfile::default(),
        );
        assert_eq!(mode, PlaybackMode::Transcode);
        assert!(strategy.copy_video);
        assert!(strategy.copy_audio);
    }

    #[test]
    fn encodes_audio_when_the_client_cannot_decode_it() {
        let (_, strategy) = choose_strategy(
            &summary("mkv", "h264", "ac3"),
            Quality::Auto,
            &ClientProfile::default(),
        );
        assert!(strategy.copy_video);
        assert!(!strategy.copy_audio);
    }

    #[test]
    fn hevc_needs_a_full_transcode() {
        let (_, strategy) = choose_strategy(
            &summary("mkv", "hevc", "aac"),
            Quality::Auto,
            &ClientProfile::default(),
        );
        assert!(!strategy.copy_video);
        assert!(strategy.copy_audio);
    }

    #[test]
    fn a_quality_cap_forces_a_video_encode() {
        let (_, strategy) = choose_strategy(
            &summary("mp4", "h264", "aac"),
            Quality::P720,
            &ClientProfile::default(),
        );
        assert!(!strategy.copy_video);
        assert!(strategy.copy_audio);
    }

    #[test]
    fn hdr_never_copies_to_a_standard_display() {
        let mut hdr = summary("mkv", "h264", "aac");
        hdr.hdr = true;
        let (_, strategy) = choose_strategy(&hdr, Quality::Auto, &ClientProfile::default());
        assert!(!strategy.copy_video);
    }
}

#[cfg(test)]
mod preview_tests {
    use super::preview_start;

    #[test]
    fn a_preview_starts_a_tenth_in_or_at_zero_without_a_length() {
        assert_eq!(preview_start(Some(5400.0)), 540.0);
        assert_eq!(preview_start(None), 0.0);
    }
}
