//! Playback decisions and HLS transcoding.
//!
//! A [`TranscodeSession`] owns one ffmpeg process and one work directory. Kill
//! and cleanup always happen together so a crashed or dropped session never
//! leaves a process or files behind.

use crate::domain::Error;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;

/// Default directory that holds one work dir per transcode session.
pub const DEFAULT_TRANSCODE_BASE: &str = "/tmp/onerarrt-transcode";

pub const HLS_SEGMENT_SECONDS: u32 = 4;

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

    fn video_args(&self) -> Vec<String> {
        match self.name.as_str() {
            "h264_vaapi" => vec![
                "-vaapi_device".into(),
                vaapi_device(),
                "-vf".into(),
                "format=nv12,hwupload".into(),
                "-qp".into(),
                "23".into(),
            ],
            "h264_qsv" => vec![
                "-global_quality".into(),
                "23".into(),
                "-pix_fmt".into(),
                "nv12".into(),
            ],
            "h264_nvenc" => vec![
                "-preset".into(),
                "p4".into(),
                "-cq".into(),
                "23".into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
            ],
            _ => vec![
                "-preset".into(),
                "veryfast".into(),
                "-crf".into(),
                "23".into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
            ],
        }
    }
}

fn vaapi_device() -> String {
    std::env::var("ONERARRT_VAAPI_DEVICE").unwrap_or_else(|_| "/dev/dri/renderD128".to_string())
}

fn listed_encoders() -> String {
    Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}

fn encoder_works(name: &str) -> bool {
    let mut cmd = Command::new("ffmpeg");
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
pub fn detect_encoder() -> EncoderChoice {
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

/// One live transcode. Dropping it kills ffmpeg and removes the work dir.
#[derive(Debug)]
pub struct TranscodeSession {
    pub id: String,
    pub work_dir: PathBuf,
    pub child: Option<Child>,
    pid: Option<u32>,
    encoder: EncoderChoice,
}

impl TranscodeSession {
    /// Build a session inside an existing work dir. Use [`Self::with_base`] to
    /// create a unique dir under a base directory.
    pub fn new(id: String, work_dir: PathBuf) -> Self {
        Self {
            id,
            work_dir,
            child: None,
            pid: None,
            encoder: detect_encoder(),
        }
    }

    /// Build a session that uses a specific encoder. Tests use this to force
    /// software encoding when hardware may be present.
    pub fn new_with_encoder(id: String, work_dir: PathBuf, encoder: EncoderChoice) -> Self {
        Self {
            id,
            work_dir,
            child: None,
            pid: None,
            encoder,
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

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn encoder(&self) -> &EncoderChoice {
        &self.encoder
    }

    pub fn playlist_path(&self) -> PathBuf {
        self.work_dir.join("master.m3u8")
    }

    pub fn playlist_exists(&self) -> bool {
        self.playlist_path().exists()
    }

    /// True while the ffmpeg child has not exited.
    pub fn is_running(&mut self) -> bool {
        match self.child.as_mut() {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => false,
        }
    }

    /// Spawn ffmpeg to write an fMP4 HLS playlist into the work dir.
    pub fn start_hls(&mut self, input: &str) -> Result<(), Error> {
        let mut command = Command::new("ffmpeg");
        command
            .current_dir(&self.work_dir)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i", input])
            // Keep one video stream and the first audio stream when present.
            .args(["-map", "0:v:0", "-map", "0:a:0?"])
            .args(["-c:v"])
            .arg(&self.encoder.name)
            .args(self.encoder.video_args())
            .args(["-c:a", "aac", "-b:a", "128k", "-ac", "2"])
            .args(["-f", "hls", "-hls_time"])
            .arg(HLS_SEGMENT_SECONDS.to_string())
            .args([
                "-hls_playlist_type",
                "vod",
                "-hls_segment_type",
                "fmp4",
                "-hls_flags",
                "independent_segments",
                "-hls_segment_filename",
                "seg_%05d.m4s",
                "master.m3u8",
            ])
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

/// Create an empty registry. The first call in a process also removes work
/// dirs left behind by an earlier run.
pub fn new_registry() -> Registry {
    static STARTUP_CLEAN: OnceLock<()> = OnceLock::new();
    STARTUP_CLEAN.get_or_init(|| cleanup_stale_dirs(transcode_base()));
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

/// Remove every leftover work dir under `base`, leaving the base itself.
pub fn cleanup_stale_dirs(base: PathBuf) {
    let Ok(entries) = std::fs::read_dir(&base) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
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
