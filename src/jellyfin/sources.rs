//! One Jellyfin media source per playable file of an item.
//!
//! A movie with a separate English file and a separate Latin American Spanish
//! file is one item with two sources. The source whose audio matches the
//! user's preferred language comes first, so clients that play the first source
//! do the right thing without any extra negotiation.

use super::{DbItem, audio};
use crate::db::SqlitePool;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// A file of an item, with the audio streams it really has.
#[derive(Debug)]
pub(super) struct FileStreams {
    pub path: PathBuf,
    pub audio: Vec<serde_json::Value>,
    pub default_audio: u32,
}

/// Every playable file of an item: its own file first, then its copies.
pub(super) async fn files(pool: Option<&SqlitePool>, item: &DbItem) -> Vec<PathBuf> {
    let mut files = vec![PathBuf::from(&item.path)];
    if let Some(pool) = pool
        && let Ok(copies) = crate::media::copies::list(pool, &item.id).await
    {
        files.extend(copies.into_iter().map(|copy| copy.path));
    }
    files
}

/// A stable id for one source. The path is part of it, so two sources of the
/// same item never share an id.
pub(super) fn source_id(item_id: &str, path: &str) -> String {
    Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("mediasource:{item_id}:{path}").as_bytes(),
    )
    .to_string()
}

/// Probe every file and put the one matching `preferred` first.
///
/// Call it inside `spawn_blocking`: it runs ffprobe once per file.
pub(super) fn streams(files: Vec<PathBuf>, preferred: &str) -> Vec<FileStreams> {
    let probed: Vec<FileStreams> = files
        .into_iter()
        .map(|path| {
            let (audio, default_audio) = audio::audio_streams(&path.to_string_lossy(), preferred);
            FileStreams {
                path,
                audio,
                default_audio,
            }
        })
        .collect();
    let paths: Vec<PathBuf> = probed.iter().map(|info| info.path.clone()).collect();
    let mut ordered = probed;
    if let Some(index) = crate::media::copies::choose(&paths, preferred) {
        ordered.rotate_left(index);
    }
    ordered
}

/// The file a client asked for by `MediaSourceId`, or the item's own file when
/// the id is absent or unknown.
pub(super) async fn resolve(
    pool: Option<&SqlitePool>,
    item: &DbItem,
    media_source_id: Option<&str>,
) -> PathBuf {
    let Some(wanted) = media_source_id else {
        return PathBuf::from(&item.path);
    };
    files(pool, item)
        .await
        .into_iter()
        .find(|path| source_id(&item.id, &path.to_string_lossy()) == wanted)
        .unwrap_or_else(|| PathBuf::from(&item.path))
}

/// The size to report for a source: the file's own size when it exists.
pub(super) fn size_of(path: &Path, fallback: i64) -> i64 {
    std::fs::metadata(path)
        .map(|meta| meta.len() as i64)
        .unwrap_or(fallback)
}

/// One `MediaSource` object for a file of `item`.
pub(super) fn json(
    item: &DbItem,
    info: &FileStreams,
    direct: bool,
    session: &str,
) -> serde_json::Value {
    let path = info.path.to_string_lossy().to_string();
    let container = super::container_of(&path);
    let source_id = source_id(&item.id, &path);
    let mut streams = vec![serde_json::json!({
        "Index": 0,
        "Type": "Video",
        "Codec": super::video_codec_of(&path),
        "IsDefault": true,
    })];
    streams.extend(info.audio.iter().cloned());
    serde_json::json!({
        "Id": source_id,
        "Name": item.title,
        "Path": path,
        "Protocol": "File",
        "Container": container,
        "Size": size_of(&info.path, item.size),
        "RunTimeTicks": 0,
        "Bitrate": 0,
        "DefaultAudioStreamIndex": info.default_audio,
        "MediaStreams": streams,
        "SupportsDirectPlay": direct,
        "SupportsDirectStream": true,
        "SupportsTranscoding": true,
        "DirectStreamUrl": format!(
            "/Videos/{}/stream?static=true&MediaSourceId={}",
            item.id, source_id
        ),
        "TranscodingUrl": format!(
            "/Videos/{}/master.m3u8?MediaSourceId={}&PlaySessionId={}",
            item.id, source_id, session
        ),
        "TranscodingSubProtocol": "hls",
        "TranscodeReasons": if direct { serde_json::json!([]) } else { serde_json::json!(["ContainerNotSupported"]) },
    })
}
