//! Plain data the screens read and the responses fill.
//!
//! Kept out of `lib.rs` so the app shell stays readable; the crate re-exports
//! every type here, so `crate::DownloadRow` still resolves.

use crate::i18n;
#[derive(Default, Clone)]
pub struct DownloadRow {
    pub name: String,
    pub progress: f64,
    pub state: String,
    pub eta: i64,
    pub size: u64,
    pub hash: String,
    pub ratio: f64,
    pub dlspeed: u64,
    pub seeds: i64,
    pub added_on: i64,
}

/// One torrent grabbed by the pipeline, from grab to import.
#[derive(Default, Clone)]
pub struct GrabRow {
    pub title: String,
    pub state: String,
    pub error: Option<String>,
    pub progress: f64,
    pub created_at: String,
}

#[derive(Default, Clone)]
pub struct LibraryMatch {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub year: i32,
}

#[derive(Default, Clone)]
pub struct RequestMatch {
    pub title: String,
    pub kind: String,
    pub year: i32,
    pub status: String,
}

#[derive(Default, Clone)]
pub struct SubtitleMatch {
    pub path: String,
    pub language: String,
}

#[derive(Default, Clone)]
pub struct ScheduledTask {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub interval_seconds: i64,
    pub last_run: Option<String>,
    pub next_run: Option<String>,
}

#[derive(Default, Clone)]
pub struct ReleaseRow {
    pub title: String,
    pub indexer: String,
    pub url: String,
    pub size: u64,
    pub quality_hint: Option<String>,
}

#[derive(Default, Clone)]
pub struct IndexerForm {
    pub name: String,
    pub url: String,
    pub api_key: String,
}

/// One TMDB search result shown on the Discover screen.
#[derive(Default, Clone)]
pub struct MetadataRow {
    pub title: String,
    pub year: Option<i32>,
    pub overview: String,
    pub poster_url: Option<String>,
    pub tmdb_id: Option<i64>,
    /// `movie` or `series`, as `/requests` takes it.
    pub kind: String,
}

/// One filename match waiting for a human decision.
#[derive(Default, Clone)]
pub struct ConfirmationRow {
    pub id: i64,
    pub filename: String,
    pub title: String,
    pub kind: String,
    pub confidence: f32,
    pub poster_url: Option<String>,
}

/// One media request shown on the Requests screen.
#[derive(Default, Clone)]
pub struct RequestRow {
    pub id: i64,
    pub title: String,
    pub year: Option<i32>,
    pub kind: String,
    pub status: String,
    pub requested_by: String,
    pub created_at: String,
    pub quality_profile_id: Option<String>,
}

/// One indexed media item shown on the Home, Library, Detail and Seasons screens.
#[derive(Default, Clone)]
pub struct LibraryItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub year: Option<i32>,
    pub size: u64,
    pub monitor_mode: String,
    pub path: String,
    /// Saved playback position in seconds; zero when never started.
    pub resume_seconds: f64,
    pub watched: bool,
    /// When the position was last saved, for ordering Continue watching.
    pub played_at: Option<String>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
}

impl LibraryItem {
    /// Started and not finished.
    pub fn in_progress(&self) -> bool {
        self.resume_seconds > 1.0 && !self.watched
    }

    pub fn is_episode(&self) -> bool {
        self.kind.eq_ignore_ascii_case("series") || self.kind.eq_ignore_ascii_case("anime")
    }

    pub fn season_number(&self) -> i64 {
        self.season.unwrap_or(1)
    }

    /// The series folder name for an episode: the parent folder, or the one above a
    /// `Season 01` / `S01` / `Specials` folder.
    pub fn series_name(&self) -> Option<String> {
        if !self.is_episode() {
            return None;
        }
        let mut folders = self.path.rsplit(['/', '\\']).skip(1);
        let parent = folders.next().filter(|name| !name.is_empty())?;
        let lower = parent.to_lowercase();
        let season_folder = lower.starts_with("season")
            || lower == "specials"
            || (lower.starts_with('s') && lower[1..].chars().all(|c| c.is_ascii_digit()));
        let name = if season_folder {
            folders.next().unwrap_or(parent)
        } else {
            parent
        };
        Some(name.to_string())
    }

    /// The episode's own title, without the `Show - S01E02 - ` prefix of its file name.
    pub fn episode_title(&self) -> &str {
        self.title
            .rsplit_once(" - ")
            .filter(|(head, _)| head.to_uppercase().contains('E'))
            .map_or(self.title.as_str(), |(_, tail)| tail)
    }

    /// `S1 E2 · Title`, or the title alone when the numbers are unknown.
    pub fn episode_label(&self) -> String {
        match self.episode {
            Some(episode) => format!(
                "S{} E{} · {}",
                self.season_number(),
                episode,
                self.episode_title()
            ),
            None => self.episode_title().to_string(),
        }
    }

    /// Year as text, or `Unknown` when the index has no year.
    pub fn year_label(&self) -> String {
        self.year
            .filter(|year| *year > 0)
            .map(|year| year.to_string())
            .unwrap_or_else(|| "Unknown".to_string())
    }

    /// A card caption: the kind and the year when known, else the kind alone (`Movie`).
    pub fn caption(&self, lang: i18n::Lang) -> String {
        let mut parts = vec![i18n::t(lang, &format!("kind-{}", self.kind.to_lowercase()))];
        if let Some(year) = self.year.filter(|year| *year > 0) {
            parts.push(year.to_string());
        }
        if let Some(quality) = quality_of(&self.path) {
            parts.push(quality.to_string());
        }
        if self.monitor_mode == "none" {
            parts.push(i18n::t(lang, "Not monitored"));
        }
        parts.join(" · ")
    }

    /// Human readable size, for example `1.5 GB`.
    pub fn size_label(&self) -> String {
        crate::format_size(self.size)
    }
}

/// The resolution a file name states (`1080p`), as a short badge (`4K`), when it names one.
pub fn quality_of(path: &str) -> Option<&'static str> {
    let lower = path.to_ascii_lowercase();
    [
        ("2160p", "4K"),
        ("1080p", "1080p"),
        ("720p", "720p"),
        ("480p", "480p"),
    ]
    .into_iter()
    .find(|(needle, _)| lower.contains(needle))
    .map(|(_, label)| label)
}

/// One configured import list.
#[derive(Default, Clone)]
pub struct ImportListRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
}

/// One subtitle search result from the provider.
#[derive(Default, Clone)]
pub struct SubtitleHitRow {
    pub provider: String,
    pub id: String,
    pub language: String,
    pub title: String,
    pub downloads: i64,
}

/// One subtitle candidate, scored against the file it would be attached to.
#[derive(Default, Clone)]
pub struct ScoredSubtitle {
    /// Which provider offered it, so the download asks the right one.
    pub provider: String,
    /// The provider's own identifier, opaque to us.
    pub id: String,
    pub language: String,
    pub release: String,
    pub downloads: i64,
    /// 0 to 100. Higher means the release looks like the file.
    pub score: u32,
    /// The resolution the release names, when it names one.
    pub resolution: String,
    /// The source family the release names (`WEB-DL`, `BluRay`, ...).
    pub source: String,
    /// The release group, when the name carries one.
    pub group: String,
    pub fps: Option<f64>,
    /// `Some(true)` when the resolution matches the file, `Some(false)` when it does not.
    pub same_resolution: Option<bool>,
    pub same_source: Option<bool>,
    pub same_group: bool,
    pub same_fps: Option<bool>,
    pub hearing_impaired: bool,
    pub machine_translated: bool,
}

/// One import history entry.
#[derive(Default, Clone)]
pub struct HistoryRow {
    pub source: String,
    pub status: String,
    pub reason: Option<String>,
    pub created_at: String,
}

/// One buffered log line from `/api/v1/debug/logs`. The server already
/// redacted secrets before this line entered its buffer.
#[derive(Default, Clone)]
pub struct LogRow {
    pub timestamp: String,
    pub level: String,
    pub target: String,
    pub message: String,
}

/// One admin user row from `GET /users`.
#[derive(Default, Clone)]
pub struct UserRow {
    pub id: String,
    pub name: String,
    pub role: String,
    pub auth_source: String,
    pub has_password: bool,
}

/// Per-user permissions from `GET /users/{id}/permissions`.
#[derive(Default, Clone)]
pub struct UserPermissionsRow {
    pub user: String,
    pub role: String,
    pub allow_delete_media: bool,
    pub allow_download: bool,
}

/// Per-user request settings from `GET /users/{id}/settings`.
#[derive(Default, Clone)]
pub struct UserSettingsRow {
    pub user: String,
    pub max_rating: Option<String>,
    pub can_request: bool,
    pub can_request_4k: bool,
    pub max_quality_profile_id: Option<String>,
}

/// One quality profile from `GET /profiles`, as the request picker shows it.
#[derive(Default, Clone)]
pub struct ProfileInfo {
    /// What a request stores and what the user cap compares.
    pub id: String,
    pub name: String,
    /// True for the profiles shipped with the server; they cannot be deleted.
    pub builtin: bool,
    pub cutoff: Option<String>,
    pub qualities: Vec<String>,
    /// Audio every release must carry, on top of the tiers.
    pub required_audio: Vec<String>,
    /// Ordered language preferences: the first tier a release satisfies wins.
    pub tiers: Vec<ProfileTier>,
}

/// One language preference inside a profile, e.g. "French audio" then
/// "French subtitles, original audio".
#[derive(Default, Clone)]
pub struct ProfileTier {
    pub name: Option<String>,
    pub score: i32,
    pub audio: Vec<String>,
    pub subs: Vec<String>,
}

/// Draft of a profile in Settings > Quality profiles. Every field is a
/// text edit because it comes straight from an input; the server parses it.
#[derive(Default, Clone)]
pub struct ProfileForm {
    /// Empty for a new profile.
    pub id: String,
    pub name: rune::TextEdit,
    pub cutoff: rune::TextEdit,
    /// Comma-separated qualities, e.g. "720p, 1080p".
    pub allowed: rune::TextEdit,
    /// Comma-separated language codes, e.g. "fr".
    pub required_audio: rune::TextEdit,
    pub tiers: Vec<TierForm>,
}

/// One language tier being edited. The audio and subs lists are
/// comma-separated language codes.
#[derive(Default, Clone)]
pub struct TierForm {
    pub name: rune::TextEdit,
    pub score: rune::TextEdit,
    pub audio: rune::TextEdit,
    pub subs: rune::TextEdit,
}

/// What a profile does, in one line: the best quality it accepts, then the
/// language it wants first and the fallback after the arrow.
pub fn profile_plan(lang: i18n::Lang, profile: &ProfileInfo) -> String {
    let mut parts = Vec::new();
    if let Some(best) = profile.qualities.last() {
        parts.push(i18n::t(lang, "Up to {q}").replace("{q}", best));
    }
    if profile.tiers.is_empty() {
        parts.push(i18n::t(lang, "Any language"));
    } else {
        let tiers: Vec<String> = profile
            .tiers
            .iter()
            .map(|tier| tier_plan(lang, tier))
            .collect();
        parts.push(tiers.join(" → "));
    }
    parts.join(" · ")
}

/// One tier as a person reads it: "Audio: French + Subtitles: French".
pub fn tier_plan(lang: i18n::Lang, tier: &ProfileTier) -> String {
    let mut parts = Vec::new();
    if !tier.audio.is_empty() {
        parts.push(format!(
            "{}: {}",
            i18n::t(lang, "Audio"),
            language_names(&tier.audio)
        ));
    }
    if !tier.subs.is_empty() {
        parts.push(format!(
            "{}: {}",
            i18n::t(lang, "Subtitles"),
            language_names(&tier.subs)
        ));
    }
    if parts.is_empty() {
        i18n::t(lang, "Any language")
    } else {
        parts.join(" + ")
    }
}

/// Language codes as names: `fr` becomes `French`, an unknown code stays
/// upper case.
pub fn language_names(codes: &[String]) -> String {
    codes
        .iter()
        .map(|code| {
            i18n::MEDIA_LANGUAGES
                .iter()
                .find(|(known, _, _)| known == code)
                .map_or_else(|| code.to_uppercase(), |(_, name, _)| (*name).to_string())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Per-user request quota from `GET /users/{id}/quota`.
#[derive(Default, Clone)]
pub struct UserQuotaRow {
    pub user: String,
    pub limit_per_period: i64,
    pub period_days: i64,
}

/// Global request auto-approval flags from `GET /settings/requests`.
#[derive(Default, Clone)]
pub struct RequestSettingsRow {
    pub auto_approve: bool,
    pub auto_approve_4k: bool,
}

/// One loaded plugin from `GET /plugins`.
#[derive(Default, Clone)]
pub struct PluginInfo {
    pub name: String,
    pub loaded: bool,
    pub error: Option<String>,
}

/// One plugin target from `GET /plugins`.
#[derive(Default, Clone)]
pub struct PluginTarget {
    pub id: i64,
    pub name: String,
    pub plugin: Option<String>,
}

/// Download client health from `GET /download-clients/{name}/health`.
#[derive(Default, Clone)]
pub struct ClientHealth {
    pub name: String,
    pub reachable: bool,
    pub app_version: Option<String>,
    pub webapi_version: Option<String>,
    pub dl_speed: u64,
    pub up_speed: u64,
    pub error: Option<String>,
}

/// One torrent from `GET /download-clients/{name}/torrents`.
#[derive(Default, Clone)]
pub struct TorrentRow {
    pub hash: String,
    pub name: String,
    pub state: String,
    pub progress: f64,
    pub ratio: f64,
    pub size: u64,
    pub dlspeed: u64,
    pub upspeed: u64,
}

/// One tracker aggregate from `GET /download-clients/{name}/tracker-stats`.
#[derive(Default, Clone)]
pub struct TrackerStatRow {
    pub host: String,
    pub torrents: u64,
    pub size: u64,
    pub average_ratio: f64,
}

/// One RSS feed from `GET /download-clients/{name}/rss/feeds`.
#[derive(Default, Clone)]
pub struct RssFeedRow {
    pub path: String,
    pub url: Option<String>,
    pub title: Option<String>,
    pub last_build_date: Option<String>,
    pub is_loading: bool,
    pub has_error: bool,
}

/// One RSS download rule from `GET /download-clients/{name}/rss/rules`.
#[derive(Default, Clone, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RssRule {
    pub enabled: bool,
    pub must_contain: String,
    pub must_not_contain: String,
    pub use_regex: bool,
    pub episode_filter: String,
    pub smart_filter: bool,
    pub previously_matched_episodes: Vec<String>,
    pub affected_feeds: Vec<String>,
    pub ignore_days: i64,
    pub last_match: String,
    pub add_paused: Option<bool>,
    pub assigned_category: String,
    pub save_path: String,
    pub torrent_content_layout: Option<String>,
}

/// One RSS rule entry, pairing the rule name with its payload.
#[derive(Default, Clone)]
pub struct RssRuleRow {
    pub name: String,
    pub rule: RssRule,
}

/// One torrent rule from `GET /torrent-rules`.
#[derive(Default, Clone)]
pub struct TorrentRuleRow {
    pub id: i64,
    pub name: String,
    pub conditions: TorrentRuleConditions,
    pub action: String,
    pub action_param: Option<String>,
    pub enabled: bool,
    pub download_client: Option<String>,
}

/// Torrent rule conditions, each omitted when unset.
#[derive(Default, Clone)]
pub struct TorrentRuleConditions {
    pub older_than_days: Option<i64>,
    pub completed_before_days: Option<i64>,
    pub seeding_time_hours: Option<i64>,
    pub ratio_at_least: Option<f64>,
}

/// One playback session from `GET /sessions`.
#[derive(Default, Clone)]
pub struct SessionRow {
    pub id: String,
    pub user_id: String,
    pub user_name: String,
    pub item_id: String,
    pub position_ticks: i64,
    pub is_paused: bool,
}

/// The guest session that owns this page, from `GET /guest`.
#[derive(Default, Clone)]
pub struct GuestInfo {
    pub label: String,
    pub scope: String,
    pub item_id: Option<String>,
    pub expires_at: String,
    pub session_id: String,
}

/// One invitation shown on Settings > Guest links.
#[derive(Default, Clone)]
pub struct GuestLinkRow {
    pub id: String,
    pub label: String,
    pub scope: String,
    pub item_title: String,
    pub expires_at: String,
    pub max_uses: Option<i64>,
    pub max_per_ip: Option<i64>,
    pub uses: i64,
    pub active: bool,
    pub revoked: bool,
    pub expired: bool,
}

/// One cast or crew member of the item or series currently open.
#[derive(Default, Clone)]
pub struct Credit {
    pub name: String,
    /// The character for a cast member, the job for a crew member.
    pub role: String,
    pub photo_url: Option<String>,
}

/// What TMDB knows about the item currently open, from `/api/v1/items/{id}/details`.
#[derive(Default, Clone)]
pub struct ItemDetails {
    /// TMDB matched this item, so the review, cast and crew below are real.
    pub has_tmdb: bool,
    /// What the index knows: when the file arrived, its quality profile, whether the
    /// pipeline still watches it (`None` while the answer is unknown).
    pub added_at: Option<String>,
    pub quality_profile: Option<String>,
    pub monitored: Option<bool>,
    /// The title the provider knows, in the viewer's language.
    pub title: Option<String>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
    pub genres: Vec<String>,
    pub runtime_minutes: Option<u32>,
    pub vote_average: Option<f32>,
    pub release_date: Option<String>,
    pub status: Option<String>,
    pub cast: Vec<Credit>,
    pub crew: Vec<Credit>,
}

/// One episode TMDB lists for the series currently open.
#[derive(Default, Clone)]
pub struct EpisodeInfo {
    pub episode_number: i64,
    pub name: String,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub runtime_minutes: Option<u32>,
    pub still_url: Option<String>,
    pub vote_average: Option<f32>,
    pub on_disk: bool,
    /// Size of the file on disk, when this episode has one.
    pub size: Option<u64>,
}

/// One season of `/api/v1/items/{id}/episodes`.
#[derive(Default, Clone)]
pub struct SeasonInfo {
    pub season_number: i64,
    pub name: Option<String>,
    pub overview: Option<String>,
    pub episodes: Vec<EpisodeInfo>,
}

/// What TMDB knows about one episode file, from `/api/v1/items/{id}/episode-details`.
#[derive(Default, Clone)]
pub struct EpisodeDetails {
    pub has_tmdb: bool,
    pub series_title: Option<String>,
    pub season: i64,
    pub episode: i64,
    pub name: Option<String>,
    pub overview: Option<String>,
    pub air_date: Option<String>,
    pub runtime_minutes: Option<u32>,
    pub vote_average: Option<f32>,
    pub still_url: Option<String>,
    pub size: Option<u64>,
    pub cast: Vec<Credit>,
    pub crew: Vec<Credit>,
}

/// One scan run shown on the Tasks screen.
#[derive(Default, Clone)]
pub struct TaskRow {
    pub id: i64,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub files_seen: i64,
    pub files_changed: i64,
    pub status: String,
}

/// Counts from `/api/v1/stats`.
#[derive(Default, Clone)]
pub struct Stats {
    pub movies: i64,
    pub series: i64,
    pub anime: i64,
    pub music: i64,
    pub total: i64,
    /// Age of the newest scan in days, `None` when the library was never scanned.
    pub days_since_scan: Option<i64>,
}

#[derive(Default, Clone)]
pub struct QueueEpisode {
    pub id: String,
    pub title: String,
    pub season: i64,
    pub episode: i64,
    pub resume_seconds: f64,
    pub watched: bool,
}

impl QueueEpisode {
    pub fn label(&self) -> String {
        format!("S{} E{} · {}", self.season, self.episode, self.title)
    }
}

/// One selectable audio or subtitle stream. Sidecar subtitles carry an id and a
/// ready-made WebVTT URL; embedded tracks carry an ffmpeg stream index.
#[derive(Default, Clone)]
pub struct TrackChoice {
    pub index: Option<u32>,
    pub sidecar: Option<i64>,
    /// The track's language tag as the file has it, `und` when unknown.
    pub language: String,
    pub label: String,
    pub image: bool,
    pub url: Option<String>,
}
