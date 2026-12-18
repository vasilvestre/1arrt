use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

pub mod features;
pub mod ffmpeg;
pub mod languages;
pub mod schedule;

#[cfg(feature = "media")]
pub mod naming;
#[cfg(any(feature = "arr", feature = "media"))]
pub mod quality;

/// One search result from an indexer. Scoring reads it, so it lives in the
/// domain layer rather than in `indexers`; `indexers::Release` re-exports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub title: String,
    pub download_url: String,
    pub size: u64,
    pub indexer: String,
    pub quality_hint: Option<String>,
    pub magnet: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaKind {
    Movie,
    Series,
    Anime,
    Music,
    Episode,
    Track,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: Uuid,
    pub kind: MediaKind,
    pub title: String,
    pub year: Option<i32>,
    pub path: PathBuf,
    pub size: u64,
    pub mtime: DateTime<Utc>,
    pub content_hash: Option<String>,
    pub metadata_json: Option<String>,
}

impl MediaItem {
    pub fn stable_id(key: &str) -> Uuid {
        Uuid::new_v5(&Uuid::NAMESPACE_URL, key.as_bytes())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Db(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanProgress {
    pub files_seen: i64,
    pub files_changed: i64,
    pub status: String,
    pub message: Option<String>,
}

/// Metadata provider trait (TMDB/TVDB/MusicBrainz).
pub trait MetadataProvider: Send + Sync {
    fn name(&self) -> &'static str;
}

/// A trivial test provider.
pub struct TestMetadataProvider;
impl MetadataProvider for TestMetadataProvider {
    fn name(&self) -> &'static str {
        "test"
    }
}
