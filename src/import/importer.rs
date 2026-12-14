//! High-level import pipeline: turn a downloaded file and its metadata into a
//! library path, then transfer it safely.

use std::path::{Path, PathBuf};

use crate::domain::{Error, MediaKind};
use crate::import::{
    Claim, ImportHistoryEntry, Mode, atomic_transfer, claim_destination, files_identical, trash,
};
use crate::naming::{
    NamingContext, SERIES_DATED_TEMPLATE, episode_var, format_medium, format_season,
    sanitize_relaxed,
};

/// Kind and naming metadata read from a release file name, e.g.
/// `Show.Name.S01E02.1080p.WEB.x264-GRP.mkv` or `Movie.Name.1999.1080p.BluRay-GRP.mkv`.
/// The title is the text before the episode tag (episodes) or the year (movies).
pub fn release_metadata(file_name: &str) -> (MediaKind, ImportMetadata) {
    let stem = Path::new(file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| file_name.to_string());
    let year = crate::media::matching::MatchQuery::parse(&stem).year;
    let tokens: Vec<&str> = stem
        .split(['.', '_', ' '])
        .filter(|t| !t.is_empty())
        .collect();
    let episode = crate::media::scan::parse_episode_number(&stem);
    // The title ends at the first token that is the episode tag or the year.
    let end = tokens
        .iter()
        .position(|t| {
            (episode.is_some() && crate::media::scan::parse_episode_number(t).is_some())
                || (year.is_some()
                    && t.trim_matches(['(', ')', '[', ']']) == year.unwrap().to_string())
        })
        .unwrap_or(tokens.len());
    let title = tokens[..end].join(" ").trim_matches([' ', '-']).to_string();
    let title = if title.is_empty() {
        stem.clone()
    } else {
        title
    };
    let mut meta = ImportMetadata {
        title: title.clone(),
        original_filename: Some(file_name.to_string()),
        ..Default::default()
    };
    match episode {
        Some((season, episode)) => {
            meta.series_title = Some(title);
            meta.season = Some(season);
            meta.episodes = vec![episode];
            (MediaKind::Series, meta)
        }
        None => {
            meta.year = year;
            (MediaKind::Movie, meta)
        }
    }
}

/// Metadata needed to render a destination path.
#[derive(Debug, Clone, Default)]
pub struct ImportMetadata {
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<i32>,
    pub quality_full: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_channels: Option<String>,
    pub release_group: Option<String>,
    pub media_info_video_codec: Option<String>,
    pub media_info_audio_codec: Option<String>,
    pub media_info_audio_channels: Option<String>,
    pub tmdb_id: Option<i64>,
    pub imdb_id: Option<String>,
    pub series_title: Option<String>,
    pub season: Option<i32>,
    pub episodes: Vec<i32>,
    pub air_date: Option<String>,
    pub absolute: Option<i32>,
    pub track: Option<i32>,
    pub track_title: Option<String>,
    pub medium: Option<i32>,
    pub medium_count: Option<i32>,
    pub album: Option<String>,
    pub artist: Option<String>,
    pub original_filename: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportStatus {
    Imported,
    Duplicate,
    DryRun,
    Failed,
}

impl ImportStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Imported => "imported",
            Self::Duplicate => "duplicate",
            Self::DryRun => "dry_run",
            Self::Failed => "failed",
        }
    }
}

/// Result of one import attempt.
#[derive(Debug, Clone)]
pub struct ImportReport {
    pub source: PathBuf,
    pub destination: Option<PathBuf>,
    pub mode: Mode,
    pub status: ImportStatus,
    pub reason: Option<String>,
}

impl ImportReport {
    fn new(source: &Path, mode: Mode, status: ImportStatus) -> Self {
        Self {
            source: source.to_path_buf(),
            destination: None,
            mode,
            status,
            reason: None,
        }
    }

    fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    fn with_destination(mut self, destination: PathBuf) -> Self {
        self.destination = Some(destination);
        self
    }

    /// A file refused before any move, e.g. a download whose real audio tracks
    /// do not match the profile.
    pub fn refused(source: &Path, mode: Mode, reason: impl Into<String>) -> Self {
        Self::new(source, mode, ImportStatus::Failed).with_reason(reason)
    }

    /// Append this report to the `imports` history table.
    pub async fn record(&self, pool: &sqlx::SqlitePool) -> Result<i64, Error> {
        crate::import::record_import(
            pool,
            ImportHistoryEntry {
                source: &self.source,
                destination: self.destination.as_deref(),
                mode: self.mode.as_str(),
                status: self.status.as_str(),
                reason: self.reason.as_deref(),
            },
        )
        .await
    }
}

/// Input for one import.
#[derive(Debug, Clone)]
pub struct ImportRequest<'a> {
    pub source: &'a Path,
    pub root: &'a Path,
    pub kind: MediaKind,
    pub metadata: &'a ImportMetadata,
    pub mode: Mode,
    pub dry_run: bool,
    /// When set, duplicate downloads are moved here instead of left in place.
    pub trash_root: Option<&'a Path>,
    /// Opt in to moving a failed download to the trash root. Off by default:
    /// a failed transfer leaves the source untouched unless you ask otherwise.
    pub trash_on_failure: bool,
}

impl<'a> ImportRequest<'a> {
    pub fn new(
        source: &'a Path,
        root: &'a Path,
        kind: MediaKind,
        metadata: &'a ImportMetadata,
    ) -> Self {
        Self {
            source,
            root,
            kind,
            metadata,
            mode: Mode::HardlinkPreferred,
            dry_run: false,
            trash_root: None,
            trash_on_failure: false,
        }
    }
}

/// Import one file. Never overwrites, never deletes the source unless
/// [`Mode::Move`] is requested, and always returns a report.
pub fn import(request: &ImportRequest<'_>) -> ImportReport {
    let extension = request
        .source
        .extension()
        .map(|ext| ext.to_string_lossy().to_string())
        .unwrap_or_default();

    let destination =
        match build_destination(request.root, request.kind, request.metadata, &extension) {
            Ok(path) => path,
            Err(error) => {
                return failure_report(request, &error);
            }
        };

    if request.dry_run {
        return ImportReport::new(request.source, request.mode, ImportStatus::DryRun)
            .with_destination(destination);
    }

    // A byte-identical file already at the target path is a duplicate, not a
    // collision to rename.
    if destination.exists() && files_identical(request.source, &destination) {
        return duplicate_report(request, &destination);
    }

    // Claim the exact target path atomically: when a concurrent import wins
    // the race, the loser re-checks the file now there instead of suffixing
    // a second copy or overwriting the winner.
    match claim_destination(request.source, &destination, request.mode) {
        Ok(Claim::Written(written)) => {
            ImportReport::new(request.source, request.mode, ImportStatus::Imported)
                .with_destination(written)
        }
        Ok(Claim::Occupied) if files_identical(request.source, &destination) => {
            duplicate_report(request, &destination)
        }
        Ok(Claim::Occupied) => {
            match atomic_transfer(request.source, &destination, request.mode, false) {
                Ok(written) => {
                    ImportReport::new(request.source, request.mode, ImportStatus::Imported)
                        .with_destination(written)
                }
                Err(error) => failure_report(request, &error),
            }
        }
        Err(error) => failure_report(request, &error),
    }
}

/// Report a duplicate and move the source to the trash when configured.
fn duplicate_report(request: &ImportRequest<'_>, destination: &Path) -> ImportReport {
    let mut report = ImportReport::new(request.source, request.mode, ImportStatus::Duplicate)
        .with_destination(destination.to_path_buf())
        .with_reason("destination already contains an identical file");
    if let Some(trash_root) = request.trash_root {
        match trash(request.source, trash_root) {
            Ok(trashed) => {
                report.reason = Some(format!("moved duplicate to {}", trashed.display()));
            }
            Err(error) => {
                report.status = ImportStatus::Failed;
                report.reason = Some(format!("duplicate but trash failed: {error}"));
            }
        }
    }
    report
}

fn failure_report(request: &ImportRequest<'_>, error: &Error) -> ImportReport {
    let mut report = ImportReport::new(request.source, request.mode, ImportStatus::Failed)
        .with_reason(error.to_string());
    if request.trash_on_failure
        && let Some(trash_root) = request.trash_root
    {
        match trash(request.source, trash_root) {
            Ok(trashed) => {
                report.reason = Some(format!(
                    "{}; moved failed download to {}",
                    error,
                    trashed.display()
                ));
            }
            Err(trash_error) => {
                report.reason = Some(format!(
                    "{}; trashing the failed download also failed: {trash_error}",
                    error
                ));
            }
        }
    }
    report
}

/// Import one file and append the result to the history table.
///
/// A history write failure is logged and does not undo a successful import.
pub async fn import_and_record(
    pool: &sqlx::SqlitePool,
    request: &ImportRequest<'_>,
) -> ImportReport {
    let report = import(request);
    if let Err(error) = report.record(pool).await {
        tracing::warn!(
            source = %report.source.display(),
            %error,
            "failed to record import history"
        );
    }
    report
}

/// Build the destination path for a file without touching the filesystem.
pub fn build_destination(
    root: &Path,
    kind: MediaKind,
    metadata: &ImportMetadata,
    extension: &str,
) -> Result<PathBuf, Error> {
    let context = context_for(metadata);
    let ext = normalized_extension(extension);
    let templates = crate::naming::templates();

    match kind {
        MediaKind::Movie => {
            let folder = component(&context.render(&templates.movie_folder))?;
            let mut name = context.render(&templates.movie_file);
            if let Some(group) = non_empty(metadata.release_group.as_deref()) {
                name.push('-');
                name.push_str(group);
            }
            let file = file_component(&name, &ext)?;
            Ok(root.join(folder).join(file))
        }
        MediaKind::Series | MediaKind::Episode => {
            series_destination(root, &context, &ext, &templates.series_file)
        }
        MediaKind::Anime => {
            let series = component(non_empty(context.get("Series Title")).unwrap_or("Unknown"))?;
            let template = if context.get("absolute").is_some() {
                templates.anime_file.as_str()
            } else {
                templates.series_file.as_str()
            };
            let file = file_component(&context.render(template), &ext)?;
            Ok(root.join(series).join(file))
        }
        MediaKind::Music | MediaKind::Track => music_destination(root, metadata, &context, &ext),
    }
}

fn series_destination(
    root: &Path,
    context: &NamingContext,
    ext: &str,
    file_template: &str,
) -> Result<PathBuf, Error> {
    let series = component(non_empty(context.get("Series Title")).unwrap_or("Unknown"))?;
    let season: i32 = context
        .get("season")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let season_folder = if season == 0 {
        "Specials".to_string()
    } else {
        format!("Season {}", format_season(season))
    };
    let template = if context
        .get("episode")
        .map(|value| !value.is_empty())
        .unwrap_or(false)
    {
        file_template
    } else if context.get("Air Date").is_some() {
        SERIES_DATED_TEMPLATE
    } else {
        file_template
    };
    let file = file_component(&context.render(template), ext)?;
    Ok(root.join(series).join(season_folder).join(file))
}

fn music_destination(
    root: &Path,
    metadata: &ImportMetadata,
    context: &NamingContext,
    ext: &str,
) -> Result<PathBuf, Error> {
    let artist = component(non_empty(context.get("Artist")).unwrap_or("Unknown Artist"))?;
    let album = component(non_empty(context.get("Album")).unwrap_or("Unknown Album"))?;
    let file = file_component(&context.render(crate::naming::MUSIC_FILE_TEMPLATE), ext)?;

    let mut directory = root.join(artist).join(album);
    let disc_count = metadata.medium_count.unwrap_or(1);
    if disc_count > 1 {
        let medium = metadata.medium.unwrap_or(1);
        directory = directory.join(format!("CD{}", format_medium(medium)));
    }
    Ok(directory.join(file))
}

fn context_for(metadata: &ImportMetadata) -> NamingContext {
    let mut context = NamingContext::new();
    context.insert("Movie Title", metadata.title.clone());
    context.insert_opt("Release Year", metadata.year.map(|year| year.to_string()));
    context.insert_opt("Year", metadata.year.map(|year| year.to_string()));
    context.insert_opt("Quality Full", metadata.quality_full.clone());
    context.insert_opt("Video Codec", metadata.video_codec.clone());
    context.insert_opt("Audio Codec", metadata.audio_codec.clone());
    context.insert_opt("Audio Channels", metadata.audio_channels.clone());
    context.insert_opt("Release Group", metadata.release_group.clone());
    context.insert_opt(
        "MediaInfo VideoCodec",
        metadata.media_info_video_codec.clone(),
    );
    context.insert_opt(
        "MediaInfo AudioCodec",
        metadata.media_info_audio_codec.clone(),
    );
    context.insert_opt(
        "MediaInfo AudioChannels",
        metadata.media_info_audio_channels.clone(),
    );
    context.insert_opt("TmdbId", metadata.tmdb_id.map(|id| id.to_string()));
    context.insert_opt("ImdbId", metadata.imdb_id.clone());
    context.insert_opt("Original Title", metadata.original_title.clone());
    context.insert_opt("Original Filename", metadata.original_filename.clone());

    let series_title = metadata
        .series_title
        .clone()
        .unwrap_or_else(|| metadata.title.clone());
    context.insert("Series Title", series_title);
    context.insert_opt("season", metadata.season.map(|season| season.to_string()));
    if !metadata.episodes.is_empty() {
        context.insert("episode", episode_var(&metadata.episodes));
    }
    context.insert_opt("Air Date", metadata.air_date.clone());
    context.insert_opt("absolute", metadata.absolute.map(|value| value.to_string()));
    context.insert_opt("track", metadata.track.map(|value| value.to_string()));
    context.insert_opt("Track Title", metadata.track_title.clone());
    context.insert_opt("medium", metadata.medium.map(|value| value.to_string()));
    context.insert_opt("Album", metadata.album.clone());
    context.insert_opt("Artist", metadata.artist.clone());
    context
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.is_empty())
}

fn normalized_extension(extension: &str) -> String {
    let trimmed = extension.trim_start_matches('.');
    if trimmed.is_empty() {
        String::new()
    } else {
        format!(".{trimmed}")
    }
}

/// Remove empty bracket pairs left by missing template variables, collapse
/// repeated spaces and sanitize the component for the target filesystem.
fn component(raw: &str) -> Result<String, Error> {
    let mut tidied = raw.replace("[]", "").replace("[ ]", "");
    while tidied.contains("  ") {
        tidied = tidied.replace("  ", " ");
    }
    let tidied = tidied.trim().to_string();
    if tidied.is_empty() || tidied.chars().all(|c| matches!(c, '-' | '_' | ' ' | '.')) {
        return Ok("_".to_string());
    }
    Ok(sanitize_relaxed(&tidied))
}

/// Sanitize a file name and append the extension after sanitizing, so a
/// cleaned trailing space never ends up before the dot.
fn file_component(raw: &str, extension: &str) -> Result<String, Error> {
    Ok(format!("{}{extension}", component(raw)?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn release_names_give_kind_title_and_numbers() {
        let (kind, m) = super::release_metadata(
            "Indefendable.Sans.Trace.S01E01.FRENCH.720p.WEB.AAC.2.0.H264-MTLQC.mkv",
        );
        assert_eq!(kind, MediaKind::Series);
        assert_eq!(m.series_title.as_deref(), Some("Indefendable Sans Trace"));
        assert_eq!((m.season, m.episodes.clone()), (Some(1), vec![1]));
        let (kind, m) = super::release_metadata("The.Matrix.1999.1080p.BluRay.x264-GRP.mkv");
        assert_eq!(kind, MediaKind::Movie);
        assert_eq!((m.title.as_str(), m.year), ("The Matrix", Some(1999)));
        let (kind, m) = super::release_metadata("Blade Runner 2049 (2017) 1080p.mkv");
        assert_eq!(kind, MediaKind::Movie);
        assert_eq!(
            (m.title.as_str(), m.year),
            ("Blade Runner 2049", Some(2017))
        );
    }

    use super::*;

    fn movie() -> ImportMetadata {
        ImportMetadata {
            title: "The Matrix".to_string(),
            year: Some(1999),
            quality_full: Some("Bluray-1080p".to_string()),
            release_group: Some("GROUP".to_string()),
            ..Default::default()
        }
    }

    #[test]
    fn builds_movie_path() {
        let path =
            build_destination(Path::new("/movies"), MediaKind::Movie, &movie(), "mkv").unwrap();
        assert_eq!(
            path,
            PathBuf::from("/movies/The Matrix (1999)/The Matrix (1999) [Bluray-1080p]-GROUP.mkv")
        );
    }

    #[test]
    fn builds_specials_path() {
        let metadata = ImportMetadata {
            title: "Show".to_string(),
            series_title: Some("Show".to_string()),
            season: Some(0),
            episodes: vec![5],
            ..Default::default()
        };
        let path =
            build_destination(Path::new("/tv"), MediaKind::Series, &metadata, "mkv").unwrap();
        assert!(
            path.ends_with("Show/Specials/Show - S00E05.mkv"),
            "{path:?}"
        );
    }
}
