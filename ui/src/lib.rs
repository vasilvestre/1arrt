//! Rune UI for onerarrt.

pub mod catalog;
pub mod client;
pub mod components;
pub mod hls;
pub mod i18n;
pub mod icons;
#[cfg(not(target_arch = "wasm32"))]
pub mod remote;
pub mod screens;
pub mod theme;

use client::Client;
use rune::{Cx, El, ScrollSpec, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};
use screens::*;
use std::sync::atomic::{AtomicU64, Ordering};
use theme::tokens;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Screen {
    #[default]
    Home,
    Login,
    Library,
    ItemDetail,
    Seasons,
    Search,
    Discover,
    Calendar,
    Wanted,
    Subtitles,
    Collections,
    Studios,
    ImportLists,
    Downloads,
    Requests,
    Settings,
    Tasks,
    History,
    /// First-run setup, full page.
    Setup,
}

/// URL names of the screens, as `?screen=` takes them. Index 0 is the default.
const SCREENS: [(&str, Screen); 19] = [
    ("Home", Screen::Home),
    ("Login", Screen::Login),
    ("Library", Screen::Library),
    ("Detail", Screen::ItemDetail),
    ("Seasons", Screen::Seasons),
    ("Search", Screen::Search),
    ("Discover", Screen::Discover),
    ("Calendar", Screen::Calendar),
    ("Wanted", Screen::Wanted),
    ("Subtitles", Screen::Subtitles),
    ("Collections", Screen::Collections),
    ("Studios", Screen::Studios),
    ("Import Lists", Screen::ImportLists),
    ("Downloads", Screen::Downloads),
    ("Requests", Screen::Requests),
    ("Settings", Screen::Settings),
    ("Tasks", Screen::Tasks),
    ("History", Screen::History),
    ("Setup", Screen::Setup),
];

impl Screen {
    /// The screen's name in `?screen=`.
    pub fn slug(self) -> &'static str {
        SCREENS
            .iter()
            .find(|(_, screen)| *screen == self)
            .map_or("Home", |(slug, _)| slug)
    }

    /// Screens that need the `arr` slice: release search, the grab pipeline and
    /// the request queue. A `media` build serves none of their routes.
    pub fn needs_arr(self) -> bool {
        matches!(
            self,
            Screen::Search
                | Screen::Wanted
                | Screen::ImportLists
                | Screen::Downloads
                | Screen::Requests
        )
    }
}

/// What the server says it can do, from `/api/v1/capabilities`.
#[derive(Clone, Copy, Debug)]
pub struct Caps {
    pub media: bool,
    pub arr: bool,
    pub platform: bool,
    pub rrffmpeg: bool,
    /// A TMDB key is set: posters and title searches can be asked for.
    pub tmdb: bool,
}

impl Default for Caps {
    fn default() -> Self {
        // Before the server answers, show every screen. The response trims the
        // navigation a moment later, so nothing flashes away on a full build.
        Self {
            media: true,
            arr: true,
            platform: true,
            rrffmpeg: true,
            // Off until the server says so: posters would only answer errors.
            tmdb: false,
        }
    }
}

#[derive(Default, Clone)]
pub struct DownloadRow {
    pub name: String,
    pub progress: f64,
    pub state: String,
    pub eta: i64,
    pub size: u64,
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

    /// A card caption: the year when known, else the kind (`Movie`).
    pub fn caption(&self) -> String {
        self.year
            .filter(|year| *year > 0)
            .map_or_else(|| self.kind.clone(), |year| year.to_string())
    }

    /// Human readable size, for example `1.5 GB`.
    pub fn size_label(&self) -> String {
        format_size(self.size)
    }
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
    pub file_id: i64,
    pub language: String,
    pub title: String,
    pub downloads: i64,
}

/// One import history entry.
#[derive(Default, Clone)]
pub struct HistoryRow {
    pub source: String,
    pub status: String,
    pub reason: Option<String>,
    pub created_at: String,
}

/// An episode TMDB lists for a series that has no file on disk yet.
#[derive(Default, Clone)]
pub struct MissingEpisode {
    pub episode_number: i64,
    pub title: String,
    pub air_date: Option<String>,
}

/// One season's missing episodes, from `/api/v1/items/{id}/missing-episodes`.
#[derive(Default, Clone)]
pub struct MissingSeason {
    pub season_number: i64,
    pub episodes: Vec<MissingEpisode>,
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
}

/// Per-user player preferences.
#[derive(Clone)]
pub struct PlayerSettings {
    pub quality: String,
    pub speed: String,
    pub resume_behavior: String,
    pub autoplay_next: bool,
    pub volume: f64,
    pub auto_hide: bool,
    pub audio_language: String,
    pub subtitle_language: String,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            quality: "auto".to_string(),
            speed: "balanced".to_string(),
            resume_behavior: "ask".to_string(),
            autoplay_next: true,
            volume: 0.8,
            auto_hide: true,
            audio_language: String::new(),
            subtitle_language: String::new(),
        }
    }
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

#[derive(Default)]
pub struct PlaybackState {
    pub item_id: Option<String>,
    pub title: String,
    pub subtitle: String,
    pub mode: String,
    pub quality: String,
    pub speed: String,
    pub container: String,
    pub video_codec: String,
    pub direct_capable: bool,
    pub duration: f64,
    /// Seconds of media the server has already encoded into complete HLS segments.
    pub buffered: f64,
    /// Next clock time at which `poll` should refresh the encoded duration.
    pub status_tick: f64,
    pub resume_seconds: f64,
    pub stream_url: Option<String>,
    pub hls_url: Option<String>,
    /// Last sampled playback position, in seconds. The player element advances on its own;
    /// `poll` copies it here so the controls redraw while the video plays.
    pub position: f64,
    /// Source seconds where the current transcode session starts. The player element's clock
    /// is relative to this, while the UI shows absolute movie time.
    pub base: f64,
    /// Position to ask the server to restart the transcode at on the next load.
    pub start_hint: f64,
    /// Next clock time at which `poll` should ask for another redraw.
    pub next_tick: f64,
    /// Seconds of the current session the browser has appended to its SourceBuffer.
    pub client_buffered: f64,
    /// The gear menu over the picture, and which of its submenus is open.
    pub gear_open: bool,
    pub gear_sub: crate::screens::player::GearSub,
    /// Rune's player for the current stream; it draws the picture into the video box.
    pub player: Option<rune::Player>,
    /// MediaSource object URL feeding the player, disposed with the session.
    pub hls_source: Option<String>,
    pub volume: f64,
    pub muted: bool,
    pub rate: f64,
    /// Server playback session id. Several sessions of one item can coexist.
    pub session_id: Option<String>,
    pub error: Option<String>,
    pub loading: bool,
    pub settings_open: bool,
    /// The preferred audio and subtitle languages were applied to this video.
    pub languages_applied: bool,
    pub queue_open: bool,
    pub queue: Vec<QueueEpisode>,
    pub next_episode: Option<QueueEpisode>,
    pub previous_episode: Option<QueueEpisode>,
    pub ended: bool,
    pub countdown_until: f64,
    pub countdown_seconds: f64,
    pub replay: bool,
    pub tracks_open: bool,
    pub audio_tracks: Vec<TrackChoice>,
    pub subtitle_tracks: Vec<TrackChoice>,
    pub audio_track: Option<u32>,
    /// Selected embedded subtitle index. Image tracks are burned in by the server.
    pub subtitle_track: Option<u32>,
    /// Selected sidecar subtitle id.
    pub subtitle_sidecar: Option<i64>,
    pub burn_subtitle: bool,
    pub subtitle_url: Option<String>,
    /// The player's native WebVTT track id for `subtitle_url`, if attached.
    pub subtitle_track_id: Option<u64>,
    /// Earliest clock time at which a lost stream may start a new session.
    pub recover_at: f64,
}

impl PlaybackState {
    /// URL the player should open for the current mode.
    pub fn target_url(&self) -> Option<&str> {
        if self.mode == "direct" {
            self.stream_url.as_deref()
        } else {
            self.hls_url.as_deref()
        }
    }
}

/// Format seconds as `h:mm:ss` or `m:ss`.
pub fn format_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "0:00".to_string();
    }
    let seconds = seconds as u64;
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let seconds = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Format a byte count as text, for example `1.5 GB`.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

use std::sync::atomic::AtomicU8;
static INITIAL_SCREEN: AtomicU8 = AtomicU8::new(0);
static INITIAL_LANG: AtomicU8 = AtomicU8::new(0);
static INITIAL_QUERY: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static INITIAL_ITEM: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static INITIAL_SECTION: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// The address named a screen, so the first-run setup does not take over.
static URL_SCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// `?play=`: the item the player was showing when the page was reloaded.
static INITIAL_PLAY: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[cfg(target_arch = "wasm32")]
thread_local! {
    static HANDLE: std::cell::RefCell<Option<rune::AppHandle<State>>> = const { std::cell::RefCell::new(None) };
}

/// Native: worker threads hand their results to the UI thread through this handle.
#[cfg(not(target_arch = "wasm32"))]
static HANDLE: std::sync::OnceLock<rune::AppHandle<State>> = std::sync::OnceLock::new();

pub fn set_handle(handle: rune::AppHandle<State>) {
    #[cfg(target_arch = "wasm32")]
    HANDLE.with(|h| *h.borrow_mut() = Some(handle));
    #[cfg(not(target_arch = "wasm32"))]
    let _ = HANDLE.set(handle);
}

pub fn apply_search_results(state: &mut State, body: &str) {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(arr) = v.as_array() {
            state.search_results = arr
                .iter()
                .map(|r| ReleaseRow {
                    title: r["title"].as_str().unwrap_or("release").to_string(),
                    indexer: r["indexer"].as_str().unwrap_or("indexer").to_string(),
                    url: r["download_url"]
                        .as_str()
                        .or_else(|| r["magnet"].as_str())
                        .unwrap_or_default()
                        .to_string(),
                    size: r["size"].as_u64().unwrap_or(0),
                    quality_hint: r["quality_hint"].as_str().map(str::to_string),
                })
                .collect();
            state.status = format!("{} results", state.search_results.len());
        }
    } else {
        state.status = "search failed".to_string();
    }
}

/// Remember the server instance, and flag a change after the first answer.
pub fn apply_version(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(instance) = v["instance"].as_str().filter(|i| !i.is_empty()) else {
        return;
    };
    if state.server_instance.is_empty() {
        state.server_instance = instance.to_string();
    } else if state.server_instance != instance {
        state.server_changed = true;
    }
}

/// Handle one server event: `server` tells who answers (a new instance offers a reload) and
/// `library` means a scan ended, so the catalog is refetched. `scan` progress is not shown yet.
pub fn apply_event(state: &mut State, name: &str, body: &str) {
    match name {
        "server" => apply_version(state, body),
        "library" => reload_library(),
        _ => {}
    }
}

/// Refetch the catalog lists.
pub(crate) fn reload_library() {
    crate::client::spawn_get("items?limit=500", |s, body| apply_items(s, &body));
    crate::client::spawn_get("items/latest", |s, body| apply_latest(s, &body));
}

/// Fill the Remote access card from `GET /settings/access`.
pub fn apply_access(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let list = |key: &str| {
        v[key]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default()
    };
    state.access_listen.text = list("listen");
    state.access_allow.text = list("allow_ips");
    state.access_proxies.text = list("trusted_proxies");
    state.access_user.text = v["basic_user"].as_str().unwrap_or_default().to_string();
    state.access_pass.text.clear();
    let ifaces = v["interfaces"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|i| {
                    format!(
                        "{} {}",
                        i["name"].as_str().unwrap_or(""),
                        i["ip"].as_str().unwrap_or("")
                    )
                })
                .collect::<Vec<_>>()
                .join(" · ")
        })
        .unwrap_or_default();
    state.access_info = format!(
        "Source: {}. Password {}. Detected: {}",
        v["source"].as_str().unwrap_or("?"),
        if v["basic_password_set"].as_bool() == Some(true) {
            "set"
        } else {
            "not set"
        },
        if ifaces.is_empty() {
            "none".to_string()
        } else {
            ifaces
        },
    );
}

pub fn apply_download_clients(state: &mut State, body: &str) {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(arr) = v.as_array() {
            if let Some(first) = arr.first() {
                if state.qbit_url.text.trim().is_empty()
                    || state.qbit_url.text == "http://127.0.0.1:8080"
                {
                    state.qbit_url.text = first["url"].as_str().unwrap_or_default().to_string();
                }
                if let Some(u) = first["username"].as_str() {
                    if state.qbit_user.text.trim().is_empty() {
                        state.qbit_user.text = u.to_string();
                    }
                }
                if let Some(p) = first["save_path"].as_str() {
                    if state.qbit_savepath.text.trim().is_empty() {
                        state.qbit_savepath.text = p.to_string();
                    }
                }
                if let Some(c) = first["category"].as_str() {
                    if state.qbit_category.text.trim().is_empty() {
                        state.qbit_category.text = c.to_string();
                    }
                }
            }
            let list: Vec<String> = arr
                .iter()
                .map(|r| {
                    format!(
                        "{}\t{}",
                        r["name"].as_str().unwrap_or("client"),
                        r["url"].as_str().unwrap_or("")
                    )
                })
                .collect();
            state.download_clients = list;
        }
    }
}

/// Read `/api/v1/capabilities` and trim the UI to what the server serves.
pub fn apply_capabilities(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let list = value.get("enabled_features").and_then(|v| v.as_array());
    let flag = |name: &str| -> bool {
        value
            .get("capabilities")
            .and_then(|caps| caps.get(name))
            .and_then(|v| v.as_bool())
            .or_else(|| list.map(|items| items.iter().any(|item| item.as_str() == Some(name))))
            .unwrap_or(true)
    };
    state.caps = Caps {
        media: flag("media"),
        arr: flag("arr"),
        platform: flag("platform"),
        rrffmpeg: flag("rrffmpeg"),
        tmdb: value["tmdb_configured"].as_bool().unwrap_or(false),
    };
    if !state.available(state.screen) {
        state.screen = Screen::Home;
    }
}

pub fn apply_performance(state: &mut State, body: &str) {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body) {
        state.performance = Some((
            v["allocator"].as_str().unwrap_or("unknown").to_string(),
            v["worker_threads"].as_u64().unwrap_or(0),
        ));
    }
}

pub fn apply_indexers(state: &mut State, body: &str) {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body)
        && let Some(arr) = v.as_array()
    {
        state.indexers = arr
            .iter()
            .map(|r| {
                let name = r["name"].as_str().unwrap_or("indexer");
                let kind = r["kind"].as_str().unwrap_or("torznab");
                let url = r["url"].as_str().unwrap_or("");
                format!("{name}\t{url}\t{kind}")
            })
            .collect();
    }
}

/// Fill the Discover grid from a `Vec<SearchCandidate>` response.
pub fn apply_metadata_results(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        state.status = "metadata search failed".to_string();
        return;
    };
    let Some(items) = value.as_array() else {
        state.status = value["error"]
            .as_str()
            .unwrap_or("metadata search failed")
            .to_string();
        return;
    };
    state.discover_results = parse_metadata(items, &state.discover_kind);
    state.status = format!("{} metadata results", state.discover_results.len());
}

/// Rows of a `/metadata/{kind}/search` answer.
pub fn parse_metadata(items: &[serde_json::Value], kind: &str) -> Vec<MetadataRow> {
    items
        .iter()
        .map(|item| MetadataRow {
            title: item["title"].as_str().unwrap_or("Untitled").to_string(),
            year: item["year"].as_i64().map(|year| year as i32),
            overview: item["overview"].as_str().unwrap_or_default().to_string(),
            poster_url: item["poster"]["url"].as_str().map(str::to_string),
            tmdb_id: item["ids"]["tmdb"].as_i64(),
            kind: kind.to_string(),
        })
        .collect()
}

/// Fill the confirmation list from `/api/v1/confirmations`.
pub fn apply_confirmations(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.confirmations = items
        .iter()
        .map(|item| {
            let candidate: serde_json::Value = item["candidate_json"]
                .as_str()
                .and_then(|raw| serde_json::from_str(raw).ok())
                .unwrap_or(serde_json::Value::Null);
            ConfirmationRow {
                id: item["id"].as_i64().unwrap_or_default(),
                filename: item["filename"].as_str().unwrap_or("unknown").to_string(),
                title: candidate["title"].as_str().unwrap_or_default().to_string(),
                kind: item["kind"].as_str().unwrap_or("movie").to_string(),
                confidence: item["confidence"].as_f64().unwrap_or_default() as f32,
                poster_url: candidate["poster"]["url"].as_str().map(str::to_string),
            }
        })
        .collect();
}

/// Fill the request list from `/api/v1/requests`.
pub fn apply_requests(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.requests = items
        .iter()
        .map(|item| RequestRow {
            id: item["id"].as_i64().unwrap_or_default(),
            title: item["title"].as_str().unwrap_or("Untitled").to_string(),
            year: item["year"].as_i64().map(|year| year as i32),
            kind: item["kind"].as_str().unwrap_or("movie").to_string(),
            status: item["status"].as_str().unwrap_or("pending").to_string(),
        })
        .collect();
}

fn parse_items(body: &str) -> Vec<LibraryItem> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| LibraryItem {
            id: item["id"].as_str().unwrap_or_default().to_string(),
            kind: item["kind"].as_str().unwrap_or("Unknown").to_string(),
            title: item["title"].as_str().unwrap_or("Untitled").to_string(),
            year: item["year"].as_i64().map(|year| year as i32),
            size: item["size"].as_u64().unwrap_or(0),
            monitor_mode: item["monitor_mode"].as_str().unwrap_or("all").to_string(),
            path: item["path"].as_str().unwrap_or_default().to_string(),
            resume_seconds: item["resume_seconds"].as_f64().unwrap_or(0.0),
            watched: item["watched"].as_bool().unwrap_or(false),
            played_at: item["played_at"].as_str().map(str::to_string),
            season: item["season"].as_i64(),
            episode: item["episode"].as_i64(),
        })
        .collect()
}

/// Fill the library grid from `/api/v1/items`.
pub fn apply_items(state: &mut State, body: &str) {
    state.library = parse_items(body);
    if let Some(id) = state.resume_item.take() {
        crate::screens::player::open(state, id);
    }
}

/// Fill the recently added shelf from `/api/v1/items/latest`.
pub fn apply_latest(state: &mut State, body: &str) {
    state.latest = parse_items(body);
}

/// Fill the import list from `/api/v1/import-lists`.
pub fn apply_import_lists(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.import_lists = items
        .iter()
        .map(|item| ImportListRow {
            id: item["id"].as_i64().unwrap_or_default(),
            name: item["name"].as_str().unwrap_or("List").to_string(),
            kind: item["kind"].as_str().unwrap_or("").to_string(),
        })
        .collect();
}

/// Fill the studio list from `/api/v1/studios`.
pub fn apply_studios(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.studios = items
        .iter()
        .map(|item| item["name"].as_str().unwrap_or("Studio").to_string())
        .collect();
}

/// Fill the collection list from `/api/v1/collections`.
pub fn apply_collections(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.collections = items
        .iter()
        .map(|item| item["name"].as_str().unwrap_or("Collection").to_string())
        .collect();
}

/// Fill the subtitle provider search results.
pub fn apply_subtitle_results(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        state.status = "subtitle search failed".to_string();
        return;
    };
    let Some(items) = value.as_array() else {
        state.status = value["error"]
            .as_str()
            .unwrap_or("subtitle search failed")
            .to_string();
        return;
    };
    state.subtitle_results = items
        .iter()
        .map(|item| SubtitleHitRow {
            file_id: item["file_id"].as_i64().unwrap_or(0),
            language: item["language"].as_str().unwrap_or("en").to_string(),
            title: item["title"].as_str().unwrap_or("").to_string(),
            downloads: item["downloads"].as_i64().unwrap_or(0),
        })
        .collect();
    state.status = format!("{} subtitle results", state.subtitle_results.len());
}

/// Fill the subtitle list from `/api/v1/subtitles`.
pub fn apply_subtitles(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.subtitles = items
        .iter()
        .map(|item| {
            format!(
                "{} ({})",
                item["path"].as_str().unwrap_or(""),
                item["format"].as_str().unwrap_or("")
            )
        })
        .collect();
}

/// Fill the calendar list from `/api/v1/calendar`.
pub fn apply_calendar(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.calendar_items = items
        .iter()
        .map(|item| LibraryItem {
            id: item["id"].as_str().unwrap_or_default().to_string(),
            kind: item["kind"].as_str().unwrap_or("Unknown").to_string(),
            title: item["title"].as_str().unwrap_or("Untitled").to_string(),
            year: item["year"].as_i64().map(|y| y as i32),
            size: 0,
            monitor_mode: "all".to_string(),
            ..Default::default()
        })
        .collect();
}

/// Fill the wanted/missing list from `/api/v1/wanted`.
pub fn apply_wanted(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.wanted = items
        .iter()
        .map(|item| LibraryItem {
            id: item["id"].as_str().unwrap_or_default().to_string(),
            kind: item["kind"].as_str().unwrap_or("Unknown").to_string(),
            title: item["title"].as_str().unwrap_or("Untitled").to_string(),
            year: item["year"].as_i64().map(|y| y as i32),
            size: 0,
            monitor_mode: item["monitor_mode"].as_str().unwrap_or("all").to_string(),
            ..Default::default()
        })
        .collect();
}

/// Fill the Seasons screen's missing-episodes list from `/api/v1/items/{id}/missing-episodes`.
pub fn apply_missing_episodes(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(seasons) = value["seasons"].as_array() else {
        return;
    };
    state.missing_episodes = seasons
        .iter()
        .map(|season| MissingSeason {
            season_number: season["season_number"].as_i64().unwrap_or_default(),
            episodes: season["missing"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|e| MissingEpisode {
                    episode_number: e["episode_number"].as_i64().unwrap_or_default(),
                    title: e["title"].as_str().unwrap_or_default().to_string(),
                    air_date: e["air_date"].as_str().map(str::to_string),
                })
                .collect(),
        })
        .collect();
}

/// Fill the task table from `/api/v1/tasks`.
pub fn apply_tasks(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.tasks = items
        .iter()
        .map(|item| TaskRow {
            id: item["id"].as_i64().unwrap_or_default(),
            started_at: item["started_at"].as_str().unwrap_or_default().to_string(),
            finished_at: item["finished_at"].as_str().map(str::to_string),
            files_seen: item["files_seen"].as_i64().unwrap_or(0),
            files_changed: item["files_changed"].as_i64().unwrap_or(0),
            status: item["status"].as_str().unwrap_or("unknown").to_string(),
        })
        .collect();
}

/// Fill the import history from `/api/v1/history`.
pub fn apply_history(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.history = items
        .iter()
        .map(|item| HistoryRow {
            source: item["source"].as_str().unwrap_or_default().to_string(),
            status: item["status"].as_str().unwrap_or("unknown").to_string(),
            reason: item["reason"].as_str().map(str::to_string),
            created_at: item["created_at"].as_str().unwrap_or_default().to_string(),
        })
        .collect();
}

/// Fill free-space lines from `/api/v1/free-space`.
pub fn apply_free_space(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.free_space = items
        .iter()
        .map(|item| {
            let kind = item["kind"].as_str().unwrap_or("root");
            let free = item["free_bytes"].as_u64().unwrap_or(0);
            let total = item["total_bytes"].as_u64().unwrap_or(0);
            format!(
                "{kind}: {} free of {}",
                format_size(free),
                format_size(total)
            )
        })
        .collect();
}

/// Fill per-user player preferences from `/api/v1/player-settings`.
pub fn apply_player_settings(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let settings = &mut state.player_settings;
    settings.quality = value["quality"].as_str().unwrap_or("auto").to_string();
    settings.speed = value["speed"].as_str().unwrap_or("balanced").to_string();
    settings.resume_behavior = value["resume_behavior"]
        .as_str()
        .unwrap_or("ask")
        .to_string();
    settings.autoplay_next = value["autoplay_next"].as_bool().unwrap_or(true);
    settings.volume = value["volume"].as_f64().unwrap_or(0.8);
    settings.auto_hide = value["auto_hide"].as_bool().unwrap_or(true);
    settings.audio_language = value["audio_language"].as_str().unwrap_or("").to_string();
    settings.subtitle_language = value["subtitle_language"]
        .as_str()
        .unwrap_or("")
        .to_string();
}

/// Fill the library root inputs from `/api/v1/roots`.
pub fn apply_roots(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    if let Some(v) = value["movies"].as_str() {
        state.root_movies.text = v.to_string();
    }
    if let Some(v) = value["tv"].as_str() {
        state.root_tv.text = v.to_string();
    }
    if let Some(v) = value["anime"].as_str() {
        state.root_anime.text = v.to_string();
    }
    if let Some(v) = value["music"].as_str() {
        state.root_music.text = v.to_string();
    }
    if let Some(v) = value["trash"].as_str() {
        state.root_trash.text = v.to_string();
    }
    // A server with no library folder has nothing to show: walk through the setup,
    // unless the address asked for a page.
    let roots = [
        &state.root_movies,
        &state.root_tv,
        &state.root_anime,
        &state.root_music,
    ];
    if roots.iter().all(|root| root.text.trim().is_empty())
        && state.screen == Screen::Home
        && !URL_SCREEN.load(Ordering::Relaxed)
    {
        settings::setup::start(state);
    }
}

/// Fill the library counts from `/api/v1/stats`.
pub fn apply_stats(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    state.stats = Stats {
        movies: value["movies"].as_i64().unwrap_or(0),
        series: value["series"].as_i64().unwrap_or(0),
        anime: value["anime"].as_i64().unwrap_or(0),
        music: value["music"].as_i64().unwrap_or(0),
        total: value["total"].as_i64().unwrap_or(0),
    };
}

/// Fill the download queue from `/api/v1/downloads`.
pub fn apply_downloads(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.downloads = items
        .iter()
        .map(|item| {
            if let Some(s) = item.as_str() {
                DownloadRow {
                    name: s.to_string(),
                    ..Default::default()
                }
            } else {
                DownloadRow {
                    name: item["name"].as_str().unwrap_or("").to_string(),
                    progress: item["progress"].as_f64().unwrap_or(0.0),
                    state: item["state"].as_str().unwrap_or("").to_string(),
                    eta: item["eta"].as_i64().unwrap_or(0),
                    size: item["size"].as_u64().unwrap_or(0),
                }
            }
        })
        .collect();
}

pub fn with_handle(f: impl FnOnce(&mut State) + Send + 'static) {
    #[cfg(target_arch = "wasm32")]
    HANDLE.with(|h| {
        if let Some(handle) = h.borrow().as_ref() {
            let handle = handle.clone();
            handle.update(move |s, _tx| f(s));
        }
    });
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(handle) = HANDLE.get() {
        handle.update(move |s, _tx| f(s));
    }
}

pub struct State {
    pub screen: Screen,
    pub caps: Caps,
    pub lang: i18n::Lang,
    pub client: Client,
    pub seq: AtomicU64,
    // data
    pub search_query: String,
    pub search_results: Vec<ReleaseRow>,
    pub discover_results: Vec<MetadataRow>,
    /// TMDB titles matching the Library search, offered to request.
    pub remote_results: Vec<MetadataRow>,
    /// The query `remote_results` answers.
    pub remote_query: String,
    /// Set by each keystroke in the Library search; `poll` turns it into `remote_due`.
    pub remote_dirty: bool,
    /// Clock time at which the TMDB search runs, once typing has paused.
    pub remote_due: Option<f64>,
    pub discover_kind: String,
    pub confirmations: Vec<ConfirmationRow>,
    pub requests: Vec<RequestRow>,
    pub indexers: Vec<String>,
    /// Allocator and worker thread count reported by `/system/performance`.
    pub performance: Option<(String, u64)>,
    pub download_clients: Vec<String>,
    pub indexer_form: IndexerForm,
    pub downloads: Vec<DownloadRow>,
    pub tasks: Vec<TaskRow>,
    pub history: Vec<HistoryRow>,
    pub library: Vec<LibraryItem>,
    pub latest: Vec<LibraryItem>,
    pub wanted: Vec<LibraryItem>,
    /// Missing episodes of the series currently open on the Seasons screen.
    pub missing_episodes: Vec<MissingSeason>,
    pub calendar_items: Vec<LibraryItem>,
    pub subtitles: Vec<String>,
    pub subtitle_query: TextEdit,
    pub subtitle_results: Vec<SubtitleHitRow>,
    pub collections: Vec<String>,
    pub studios: Vec<String>,
    pub import_lists: Vec<ImportListRow>,
    pub import_list_name: TextEdit,
    pub import_list_url: TextEdit,
    pub import_list_kind: String,
    pub stats: Stats,
    pub library_filter: String,
    pub library_query: TextEdit,
    /// Library cards toggle a bulk-edit selection instead of opening.
    pub library_selecting: bool,
    /// Where the back button of a movie or series page returns to.
    pub back_screen: Screen,
    pub selected_items: Vec<String>,
    pub selected_item: Option<String>,
    /// Item the player was showing when the page was reloaded; it plays again once the
    /// library has loaded.
    pub resume_item: Option<String>,
    pub playback: PlaybackState,
    pub player_settings: PlayerSettings,
    /// The Settings area shown, as `?section=` names it.
    pub settings_section: settings::Section,
    /// Index into the first-run setup's steps.
    pub setup_step: usize,
    pub transcode: settings::TranscodeInfo,
    pub status: String,
    // editable inputs (TextEdit keeps editor state across frames)
    pub login_user: TextEdit,
    pub login_pass: TextEdit,
    /// Native: the server to sign in to.
    pub login_server: TextEdit,
    pub search_edit: TextEdit,
    pub discover_edit: TextEdit,
    pub indexer_name: TextEdit,
    pub indexer_url: TextEdit,
    pub indexer_key: TextEdit,
    pub qbit_url: TextEdit,
    pub qbit_user: TextEdit,
    pub qbit_pass: TextEdit,
    pub qbit_savepath: TextEdit,
    pub qbit_category: TextEdit,
    pub completed_dir: TextEdit,
    pub tmdb_key: TextEdit,
    pub access_listen: TextEdit,
    pub access_allow: TextEdit,
    pub access_proxies: TextEdit,
    pub access_user: TextEdit,
    pub access_pass: TextEdit,
    /// Read-only summary: where the settings come from and detected interfaces.
    pub access_info: String,
    /// `instance` from the first `server` event; a different one later means
    /// the server restarted or was updated.
    pub server_instance: String,
    pub server_changed: bool,
    pub root_movies: TextEdit,
    pub root_tv: TextEdit,
    pub root_anime: TextEdit,
    pub root_music: TextEdit,
    pub root_trash: TextEdit,
    pub free_space: Vec<String>,
    pub sched_name: TextEdit,
    pub sched_interval: TextEdit,
    pub sched_kind: String,
    pub notif_name: TextEdit,
    pub notif_url: TextEdit,
    pub notif_events: TextEdit,
    pub request_title: TextEdit,
    pub request_year: TextEdit,
    pub request_kind: String,
    pub indexer_kind: String,
}

impl Default for State {
    fn default() -> Self {
        let screen = SCREENS
            .get(usize::from(INITIAL_SCREEN.load(Ordering::Relaxed)))
            .map_or(Screen::Home, |(_, screen)| *screen);
        let item = INITIAL_ITEM.lock().ok().and_then(|item| item.clone());
        Self {
            screen,
            caps: Caps::default(),
            lang: match INITIAL_LANG.load(std::sync::atomic::Ordering::Relaxed) {
                1 => i18n::Lang::Fr,
                2 => i18n::Lang::Es,
                3 => i18n::Lang::De,
                _ => i18n::Lang::En,
            },
            client: Client::default(),
            seq: std::sync::atomic::AtomicU64::new(0),
            search_query: String::new(),
            search_results: Vec::new(),
            discover_results: Vec::new(),
            remote_results: Vec::new(),
            remote_query: String::new(),
            remote_dirty: false,
            remote_due: None,
            discover_kind: "movie".to_string(),
            confirmations: Vec::new(),
            requests: Vec::new(),
            indexers: Vec::new(),
            performance: None,
            download_clients: Vec::new(),
            indexer_form: IndexerForm::default(),
            downloads: Vec::new(),
            tasks: Vec::new(),
            history: Vec::new(),
            library: Vec::new(),
            latest: Vec::new(),
            wanted: Vec::new(),
            missing_episodes: Vec::new(),
            calendar_items: Vec::new(),
            subtitles: Vec::new(),
            subtitle_query: TextEdit::new(""),
            subtitle_results: Vec::new(),
            collections: Vec::new(),
            studios: Vec::new(),
            import_lists: Vec::new(),
            import_list_name: TextEdit::new(""),
            import_list_url: TextEdit::new(""),
            import_list_kind: "json".to_string(),
            stats: Stats::default(),
            library_filter: "All".to_string(),
            library_query: TextEdit::new(""),
            library_selecting: false,
            back_screen: Screen::Library,
            selected_items: Vec::new(),
            selected_item: item.filter(|_| matches!(screen, Screen::ItemDetail | Screen::Seasons)),
            resume_item: INITIAL_PLAY.lock().ok().and_then(|item| item.clone()),
            playback: PlaybackState::default(),
            player_settings: PlayerSettings::default(),
            settings_section: INITIAL_SECTION
                .lock()
                .ok()
                .and_then(|slug| slug.as_deref().and_then(settings::Section::from_slug))
                .unwrap_or_default(),
            setup_step: 0,
            transcode: settings::TranscodeInfo::default(),
            status: String::new(),
            login_user: TextEdit::new(""),
            login_pass: TextEdit::new("").secure(),
            login_server: TextEdit::new(""),
            search_edit: TextEdit::new(
                INITIAL_QUERY
                    .lock()
                    .ok()
                    .and_then(|q| q.clone())
                    .unwrap_or_default()
                    .as_str(),
            ),
            discover_edit: TextEdit::new(
                INITIAL_QUERY
                    .lock()
                    .ok()
                    .and_then(|q| q.clone())
                    .unwrap_or_default()
                    .as_str(),
            ),
            indexer_name: TextEdit::new(""),
            indexer_url: TextEdit::new(""),
            indexer_key: TextEdit::new(""),
            qbit_url: TextEdit::new("http://127.0.0.1:8080"),
            qbit_user: TextEdit::new("admin"),
            qbit_pass: TextEdit::new(""),
            qbit_savepath: TextEdit::new(""),
            qbit_category: TextEdit::new(""),
            completed_dir: TextEdit::new(""),
            tmdb_key: TextEdit::new(""),
            access_listen: TextEdit::new("127.0.0.1:8096"),
            access_allow: TextEdit::new(""),
            access_proxies: TextEdit::new(""),
            access_user: TextEdit::new(""),
            access_pass: TextEdit::new(""),
            access_info: String::new(),
            server_instance: String::new(),
            server_changed: false,
            root_movies: TextEdit::new(""),
            root_tv: TextEdit::new(""),
            root_anime: TextEdit::new(""),
            root_music: TextEdit::new(""),
            root_trash: TextEdit::new(""),
            free_space: Vec::new(),
            sched_name: TextEdit::new(""),
            sched_interval: TextEdit::new("3600"),
            sched_kind: "scan".to_string(),
            notif_name: TextEdit::new(""),
            notif_url: TextEdit::new(""),
            notif_events: TextEdit::new("grab,import,failure"),
            request_title: TextEdit::new(""),
            request_year: TextEdit::new(""),
            request_kind: "movie".to_string(),
            indexer_kind: "torznab".to_string(),
        }
    }
}

impl State {
    /// Open a movie's page, or its series page for an episode.
    /// The poster for a library item, when TMDB can provide one.
    pub fn poster(&self, item: &LibraryItem) -> Option<String> {
        self.caps
            .tmdb
            .then(|| crate::catalog::poster_of(&self.library, item))
    }

    pub fn open_item(&mut self, id: String) {
        let episode = self
            .library
            .iter()
            .any(|item| item.id == id && item.is_episode());
        if !matches!(self.screen, Screen::ItemDetail | Screen::Seasons) {
            self.back_screen = self.screen;
        }
        self.selected_item = Some(id.clone());
        self.missing_episodes.clear();
        self.screen = if episode {
            Screen::Seasons
        } else {
            Screen::ItemDetail
        };
        if episode && self.caps.tmdb {
            crate::client::spawn_get(&format!("items/{id}/missing-episodes"), |s, body| {
                crate::apply_missing_episodes(s, &body);
            });
        }
    }

    pub fn next(&self) -> u64 {
        self.seq.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Whether this build can show `screen`.
    pub fn available(&self, screen: Screen) -> bool {
        !screen.needs_arr() || self.caps.arr
    }
}

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let _ = cx.system_dark();
    let kit: Kit = theme::kit(true);
    sync_url(state);
    // Playing takes the whole window over the page it was started from, as media
    // centers do. Closing the player shows that page again.
    if state.playback.item_id.is_some() {
        return col()
            .w_full()
            .h_full()
            .fill(rune::Color::BLACK)
            .child(player::view(state, cx, &kit));
    }

    // First-run setup is a page of its own, like signing in.
    if state.screen == Screen::Setup {
        return col()
            .w_full()
            .h_full()
            .padding(tokens::SPACE_4)
            .fill(kit.c.bg_base)
            .scroll(rune::ScrollSpec::default())
            .child(settings::setup::view(state, cx, &kit));
    }

    // Signing in comes before the app: no navigation around it.
    if state.screen == Screen::Login {
        return col()
            .w_full()
            .h_full()
            .padding(tokens::SPACE_4)
            .fill(kit.c.bg_base)
            .child(login::view(state, cx, &kit));
    }

    let brand = col()
        .gap(2.0)
        .child(
            text("onerarrt".to_string())
                .font(kit.ty.body_medium)
                .color(kit.c.text_base),
        )
        .child(
            text("media server".to_string())
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );

    let mut sidebar = col()
        .w(tokens::SIDEBAR_W)
        .h_full()
        .padding(tokens::SPACE_2)
        .gap(tokens::SPACE_1)
        .fill(kit.c.layer_01)
        .role("navigation")
        .label("Main navigation")
        .child(brand);
    for (title, items) in nav_groups() {
        sidebar = sidebar.child(nav_group(&kit, state, title, items));
    }

    // The server decides which slices this build runs. A screen whose routes are
    // not registered falls back to Home instead of rendering empty panels.
    let screen = if state.available(state.screen) {
        state.screen
    } else {
        Screen::Home
    };
    let body = match screen {
        Screen::Login => login::view(state, cx, &kit),
        Screen::Home => home::view(state, cx, &kit),
        Screen::Library => library::view(state, cx, &kit),
        Screen::ItemDetail => detail::view(state, cx, &kit),
        Screen::Seasons => seasons::view(state, cx, &kit),
        Screen::Search => search::view(state, cx, &kit),
        Screen::Discover => discover::view(state, cx, &kit),
        Screen::Calendar => calendar::view(state, cx, &kit),
        Screen::Wanted => wanted::view(state, cx, &kit),
        Screen::Subtitles => subtitles::view(state, cx, &kit),
        Screen::Collections => collections::view(state, cx, &kit),
        Screen::Studios => studios::view(state, cx, &kit),
        Screen::ImportLists => import_lists::view(state, cx, &kit),
        Screen::Downloads => downloads::view(state, cx, &kit),
        Screen::Requests => requests::view(state, cx, &kit),
        Screen::Settings => settings::view(state, cx, &kit),
        Screen::Setup => settings::setup::view(state, cx, &kit),
        Screen::Tasks => tasks::view(state, cx, &kit),
        Screen::History => history::view(state, cx, &kit),
    };

    let mut content = col().w_full().max_w(tokens::CONTENT_MAX_W).gap(20.0);
    // A movie or series page is titled by the item itself.
    if !matches!(screen, Screen::ItemDetail | Screen::Seasons) {
        content = content.child(components::page_header(
            &kit,
            i18n::t(state.lang, page_title(screen)),
            i18n::t(state.lang, page_subtitle(screen)),
        ));
    }
    let content = content.child(body);

    let mut main = col()
        .w_full()
        .h_full()
        .grow(1.0)
        .padding(tokens::SPACE_4)
        .fill(kit.c.bg_base)
        .role("main")
        .label("Content")
        .scroll(ScrollSpec::default());
    if state.server_changed {
        main = main.child(components::reload_banner(&kit, |_: &mut State| {
            crate::client::reload_page()
        }));
    }
    let main = main.child(content);

    row().w_full().h_full().child(sidebar).child(main)
}

fn nav_groups() -> [(&'static str, &'static [(&'static str, Screen)]); 4] {
    [
        (
            "Watch",
            &[("Home", Screen::Home), ("Library", Screen::Library)],
        ),
        (
            "Get media",
            &[
                ("Discover", Screen::Discover),
                ("Requests", Screen::Requests),
                ("Search", Screen::Search),
                ("Wanted", Screen::Wanted),
                ("Calendar", Screen::Calendar),
                ("Downloads", Screen::Downloads),
            ],
        ),
        (
            "Organize",
            &[
                ("Collections", Screen::Collections),
                ("Studios", Screen::Studios),
                ("Subtitles", Screen::Subtitles),
                ("Import Lists", Screen::ImportLists),
            ],
        ),
        (
            "System",
            &[
                ("Tasks", Screen::Tasks),
                ("History", Screen::History),
                ("Settings", Screen::Settings),
            ],
        ),
    ]
}

fn nav_group(kit: &Kit, state: &State, title: &str, items: &[(&str, Screen)]) -> El {
    let visible: Vec<(&str, Screen)> = items
        .iter()
        .copied()
        .filter(|(_, screen)| state.available(*screen))
        .collect();
    if visible.is_empty() {
        return col().w_full();
    }
    let mut group = col().gap(6.0).w_full().mt(tokens::SPACE_2).child(
        text(i18n::t(state.lang, title).to_uppercase())
            .font(kit.ty.small)
            .color(kit.c.text_faint),
    );
    for (label, screen) in visible {
        let label = i18n::t(state.lang, label);
        let variant = if state.screen == screen {
            ButtonVariant::Contrast
        } else {
            ButtonVariant::Ghost
        };
        let button = Button::new(label)
            .variant(variant)
            .on_press(move |s: &mut State| s.screen = screen)
            .build(kit)
            .w_full();
        group = group.child(button);
    }
    group
}

fn page_title(s: Screen) -> &'static str {
    match s {
        Screen::Login => "Login",
        Screen::Home => "Home",
        Screen::Library => "Library",
        Screen::ItemDetail => "Item details",
        Screen::Seasons => "Seasons",
        Screen::Search => "Search",
        Screen::Discover => "Discover",
        Screen::Calendar => "Calendar",
        Screen::Wanted => "Wanted",
        Screen::Subtitles => "Subtitles",
        Screen::Collections => "Collections",
        Screen::Studios => "Studios",
        Screen::ImportLists => "Import Lists",
        Screen::Downloads => "Downloads",
        Screen::Requests => "Requests",
        Screen::Settings => "Settings",
        Screen::Tasks => "Tasks",
        Screen::History => "History",
        Screen::Setup => "Setup",
    }
}

fn page_subtitle(s: Screen) -> &'static str {
    match s {
        Screen::Login => "Sign in to your library",
        Screen::Home => "Continue watching and recently added",
        Screen::Library => "Browse your media",
        Screen::ItemDetail => "Item details and playback options",
        Screen::Seasons => "Seasons and episodes",
        Screen::Search => "Find releases across indexers",
        Screen::Discover => "Search TMDB metadata and confirm filename matches",
        Screen::Calendar => "Upcoming releases",
        Screen::Wanted => "Monitored items missing from disk",
        Screen::Subtitles => "Detected subtitle sidecars",
        Screen::Collections => "Movie collections",
        Screen::Studios => "Studios and networks",
        Screen::ImportLists => "Trakt/IMDb/TMDB/TVDB/RSS lists",
        Screen::Downloads => "Active download queue",
        Screen::Requests => "Request new media",
        Screen::Settings => "Everything this server does, one area at a time",
        Screen::Tasks => "Scheduled background tasks",
        Screen::History => "Import history",
        Screen::Setup => "Get started",
    }
}

/// Rune warms pipelines with a stand-in renderer that returns an `rgba8unorm` pipeline for
/// every request. On a `bgra8unorm` canvas the stand-in can survive into the real renderer and
/// fail WebGPU validation, leaving the page blank. Keep pipeline creation synchronous until the
/// pinned Rune revision carries the warm-cache fix.
#[cfg(target_arch = "wasm32")]
fn disable_async_pipeline_warm() {
    let global = js_sys::global();
    let Ok(gpu_device) = js_sys::Reflect::get(&global, &"GPUDevice".into()) else {
        return;
    };
    if gpu_device.is_undefined() || gpu_device.is_null() {
        return;
    }
    let Ok(prototype) = js_sys::Reflect::get(&gpu_device, &"prototype".into()) else {
        return;
    };
    let _ = js_sys::Reflect::set(
        &prototype,
        &"createRenderPipelineAsync".into(),
        &wasm_bindgen::JsValue::UNDEFINED,
    );
}

fn poll(state: &mut State, clock: f64, tx: &mut rune::Tx) -> bool {
    let searched = crate::screens::library::poll_remote_search(state, clock, tx);
    poll_player(state, clock, tx) || searched
}

/// Sample the web player's clock while it plays. The `<video>` element advances on its own, so
/// without this the controls keep the position they had when the screen was last built.
fn poll_player(state: &mut State, clock: f64, tx: &mut rune::Tx) -> bool {
    let Some(player) = state.playback.player.clone() else {
        return poll_end_card(state, clock, tx);
    };
    if apply_media_action(state, &player) {
        return true;
    }
    if state.playback.loading {
        return match player.state() {
            rune::PlayerState::Playing => {
                crate::hls::expose_player(&player);
                state.playback.loading = false;
                state.playback.next_tick = clock + 0.2;
                true
            }
            rune::PlayerState::Failed(error) => {
                state.playback.loading = false;
                state.playback.error = Some(error);
                crate::screens::player::drop_player(state);
                true
            }
            _ => {
                tx.wake_after(std::time::Duration::from_millis(100));
                false
            }
        };
    }
    if player.state() == rune::PlayerState::Ended && !state.playback.ended {
        state.playback.ended = true;
        crate::screens::player::drop_player(state);
        if state.player_settings.autoplay_next && state.playback.next_episode.is_some() {
            state.playback.countdown_until = clock + 10.0;
            state.playback.countdown_seconds = 10.0;
            tx.wake_after(std::time::Duration::from_millis(200));
        }
        return true;
    }
    let source_error = state
        .playback
        .hls_source
        .as_deref()
        .map(crate::hls::hls_source_error)
        .unwrap_or_default();
    if !source_error.is_empty() && clock >= state.playback.recover_at {
        // The server restarted or the session expired. Start a new session where the
        // viewer is, instead of leaving a dead picture on screen.
        state.playback.recover_at = clock + 3.0;
        state.playback.start_hint = state.playback.position;
        state.playback.error = Some(format!(
            "Stream lost ({}); restarting at {}",
            source_error,
            crate::format_time(state.playback.position)
        ));
        state.playback.loading = true;
        crate::screens::player::load(state);
        return true;
    }
    let relative = player.time();
    let position = state.playback.base + relative;
    let mut changed = false;
    if clock >= state.playback.status_tick {
        state.playback.status_tick = clock + 1.0;
        if let Some(session) = state.playback.session_id.clone() {
            crate::client::spawn_get(
                &format!("playback/{session}/status?position={position:.3}"),
                |state, body| {
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) {
                        state.playback.buffered =
                            state.playback.base + value["encoded_seconds"].as_f64().unwrap_or(0.0);
                    }
                },
            );
        }
    }
    if let Some(source) = &state.playback.hls_source {
        crate::hls::set_hls_playhead(source, relative);
        let client_buffered = crate::hls::hls_buffered(source);
        if (client_buffered - state.playback.client_buffered).abs() > 0.5 {
            state.playback.client_buffered = client_buffered;
            changed = true;
        }
    }
    if (position - state.playback.position).abs() > 0.05 {
        state.playback.position = position;
        changed = true;
    }
    if player.is_playing() && clock >= state.playback.next_tick {
        state.playback.next_tick = clock + 0.2;
        tx.wake_after(std::time::Duration::from_millis(200));
    }
    changed
}

/// Count down to the next episode while the end card shows.
fn poll_end_card(state: &mut State, clock: f64, tx: &mut rune::Tx) -> bool {
    if !state.playback.ended || state.playback.countdown_until <= 0.0 {
        return false;
    }
    state.playback.countdown_seconds = (state.playback.countdown_until - clock).max(0.0);
    if clock >= state.playback.countdown_until {
        if let Some(next) = state.playback.next_episode.clone() {
            crate::screens::player::open_episode(state, &next);
            return true;
        }
    }
    tx.wake_after(std::time::Duration::from_millis(200));
    true
}

/// Apply one action from the OS media controls (media keys, lock screen).
fn apply_media_action(state: &mut State, player: &rune::Player) -> bool {
    let action = crate::hls::take_media_action();
    let (verb, value) = action.split_once(':').unwrap_or((action.as_str(), ""));
    let value = value.parse::<f64>().unwrap_or(0.0);
    match verb {
        "play" => player.play(),
        "pause" => {
            player.pause();
            crate::screens::player::save(state);
        }
        "skip" => crate::screens::player::seek_to(state, state.playback.position + value),
        "seek" => crate::screens::player::seek_to(state, value),
        _ => return false,
    }
    true
}

/// Global keyboard shortcuts. Command/Ctrl chords avoid colliding with typing.
/// Whether the page is full screen. Escape there belongs to the browser, which leaves
/// full screen; only a second Escape closes the player.
#[cfg(target_arch = "wasm32")]
fn document_full_screen() -> bool {
    js_sys::Reflect::get(&js_sys::global(), &"document".into())
        .and_then(|doc| js_sys::Reflect::get(&doc, &"fullscreenElement".into()))
        .is_ok_and(|element| !element.is_null() && !element.is_undefined())
}

#[cfg(not(target_arch = "wasm32"))]
fn document_full_screen() -> bool {
    false
}

fn shortcuts(state: &mut State, key: &rune::KeyEvent, _tx: &mut rune::Tx) -> bool {
    if state.playback.item_id.is_some() {
        use crate::screens::player;
        match &key.key {
            rune::Key::Escape if document_full_screen() => return false,
            rune::Key::Escape => player::close(state),
            rune::Key::Text(t) if t == " " => player::toggle(state),
            rune::Key::Left => player::seek_to(state, state.playback.position - 10.0),
            rune::Key::Right => player::seek_to(state, state.playback.position + 30.0),
            _ => return false,
        }
        return true;
    }
    const MAP: [(char, Screen); 10] = [
        ('h', Screen::Home),
        ('l', Screen::Library),
        ('k', Screen::Search),
        ('d', Screen::Downloads),
        ('r', Screen::Requests),
        ('s', Screen::Settings),
        ('t', Screen::Tasks),
        ('w', Screen::Wanted),
        ('c', Screen::Calendar),
        ('b', Screen::Discover),
    ];
    for (letter, screen) in MAP {
        if key.is_command(letter) && state.available(screen) {
            state.screen = screen;
            return true;
        }
    }
    false
}

/// Keep `?screen=` (with `item=` for a detail page, and `play=` while the player is
/// open) in the address bar, so a reload or a shared link opens where the viewer was.
/// Other query parameters stay.
fn sync_url(state: &State) {
    let mut query = format!("screen={}", state.screen.slug().replace(' ', "%20"));
    if let Some(item) = state
        .selected_item
        .as_deref()
        .filter(|_| matches!(state.screen, Screen::ItemDetail | Screen::Seasons))
    {
        query.push_str("&item=");
        query.push_str(item);
    }
    if state.screen == Screen::Settings {
        query.push_str("&section=");
        query.push_str(state.settings_section.slug());
    }
    if let Some(item) = state.playback.item_id.as_deref() {
        query.push_str("&play=");
        query.push_str(item);
    }
    if state.lang != i18n::Lang::En {
        query.push_str("&lang=");
        query.push_str(state.lang.code());
    }
    replace_query(&query);
}

#[cfg(target_arch = "wasm32")]
fn replace_query(ours: &str) {
    thread_local! {
        static LAST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }
    if LAST.with(|last| *last.borrow() == ours) {
        return;
    }
    LAST.with(|last| *last.borrow_mut() = ours.to_string());
    let Some(window) = web_sys::window() else {
        return;
    };
    let search = window.location().search().unwrap_or_default();
    let mut query = ours.to_string();
    for pair in search.trim_start_matches('?').split('&') {
        let key = pair.split_once('=').map_or(pair, |(key, _)| key);
        if !pair.is_empty() && !matches!(key, "screen" | "item" | "play" | "section" | "lang") {
            query.push('&');
            query.push_str(pair);
        }
    }
    if let Ok(history) = window.history() {
        let _ = history.replace_state_with_url(
            &wasm_bindgen::JsValue::NULL,
            "",
            Some(&format!("?{query}")),
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn replace_query(_: &str) {}

/// Everything the app shows, fetched once at start (web) or once connected (native).
pub fn load_all() {
    crate::client::spawn_get("player-settings?user=default", |s, body| {
        crate::apply_player_settings(s, &body);
    });
    crate::client::spawn_get("system/performance", |s, body| {
        crate::apply_performance(s, &body);
    });
    crate::client::spawn_get("capabilities", |s, body| {
        crate::apply_capabilities(s, &body);
        if s.caps.media {
            crate::client::spawn_get("settings/transcode", |s, body| {
                crate::screens::settings::apply_transcode(s, &body);
            });
        }
        if !s.caps.arr {
            return;
        }
        crate::client::spawn_get("indexers", |s, body| {
            crate::apply_indexers(s, &body);
        });
        crate::client::spawn_get("download-clients", |s, body| {
            crate::apply_download_clients(s, &body);
        });
        crate::client::spawn_get("requests", |s, body| {
            crate::apply_requests(s, &body);
        });
        crate::client::spawn_get("import-lists", |s, body| {
            crate::apply_import_lists(s, &body);
        });
        crate::client::spawn_get("downloads", |s, body| {
            crate::apply_downloads(s, &body);
        });
        crate::client::spawn_get("wanted", |s, body| {
            crate::apply_wanted(s, &body);
        });
    });
    crate::client::spawn_get("settings/access", |s, body| {
        crate::apply_access(s, &body);
    });
    crate::client::spawn_get("confirmations", |s, body| {
        crate::apply_confirmations(s, &body);
    });
    reload_library();
    crate::client::spawn_get("tasks", |s, body| {
        crate::apply_tasks(s, &body);
    });
    crate::client::spawn_get("history", |s, body| {
        crate::apply_history(s, &body);
    });
    crate::client::spawn_get("stats", |s, body| {
        crate::apply_stats(s, &body);
    });
    crate::client::spawn_get("subtitles", |s, body| {
        crate::apply_subtitles(s, &body);
    });
    crate::client::spawn_get("collections", |s, body| {
        crate::apply_collections(s, &body);
    });
    crate::client::spawn_get("studios", |s, body| {
        crate::apply_studios(s, &body);
    });
    crate::client::spawn_get("calendar", |s, body| {
        crate::apply_calendar(s, &body);
    });
    crate::client::spawn_get("roots", |s, body| {
        crate::apply_roots(s, &body);
    });
    crate::client::spawn_get("free-space", |s, body| {
        crate::apply_free_space(s, &body);
    });
}

/// Native sign-in: check the server and login, then load everything and follow events.
#[cfg(not(target_arch = "wasm32"))]
pub fn connect(s: &mut State) {
    s.status = "Connecting…".to_string();
    let login = crate::remote::Login {
        server: s.login_server.text.trim().to_string(),
        user: s.login_user.text.trim().to_string(),
        password: s.login_pass.text.clone(),
    };
    crate::remote::connect(login, |s, result| match result {
        Ok(()) => {
            s.status.clear();
            s.screen = Screen::Home;
            static EVENTS: std::sync::Once = std::sync::Once::new();
            EVENTS.call_once(|| crate::client::subscribe_events(apply_event));
            load_all();
        }
        Err(error) => s.status = error,
    });
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    #[cfg(target_arch = "wasm32")]
    disable_async_pipeline_warm();
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window() {
        let search = window.location().search().unwrap_or_default();
        for pair in search.trim_start_matches('?').split('&') {
            if let Some((k, v)) = pair.split_once('=')
                && k == "q"
            {
                let decoded = v.replace('+', " ").replace("%20", " ");
                if let Ok(mut slot) = INITIAL_QUERY.lock() {
                    *slot = Some(decoded);
                }
            }
            if let Some((k, v)) = pair.split_once('=')
                && k == "screen"
            {
                let name = v.replace('+', " ").replace("%20", " ");
                URL_SCREEN.store(true, Ordering::Relaxed);
                let index = SCREENS.iter().position(|(slug, _)| *slug == name);
                INITIAL_SCREEN.store(index.unwrap_or(0) as u8, Ordering::Relaxed);
            }
            if let Some((k, v)) = pair.split_once('=')
                && k == "item"
                && let Ok(mut slot) = INITIAL_ITEM.lock()
            {
                *slot = Some(v.to_string());
            }
            if let Some((k, v)) = pair.split_once('=')
                && k == "section"
                && let Ok(mut slot) = INITIAL_SECTION.lock()
            {
                *slot = Some(v.to_string());
            }
            if let Some((k, v)) = pair.split_once('=')
                && k == "play"
                && let Ok(mut slot) = INITIAL_PLAY.lock()
            {
                *slot = Some(v.to_string());
            }
            if let Some((k, v)) = pair.split_once('=')
                && k == "lang"
                && matches!(v, "fr" | "es" | "de")
            {
                let code = match v {
                    "fr" => 1,
                    "es" => 2,
                    _ => 3,
                };
                INITIAL_LANG.store(code, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
    let app = rune::App::new(rune::AppSpec {
        poll: Some(poll),
        on_key: Some(shortcuts),
        ..rune::AppSpec::new("onerarrt", (1200.0, 800.0), State::default, view)
    });
    set_handle(app.handle());
    #[cfg(target_arch = "wasm32")]
    {
        crate::client::subscribe_events(apply_event);
        load_all();
    }
    #[cfg(not(target_arch = "wasm32"))]
    with_handle(|s| {
        s.screen = Screen::Login;
        if let Some(login) = crate::remote::saved() {
            s.login_server = TextEdit::new(&login.server);
            s.login_user = TextEdit::new(&login.user);
            s.login_pass = TextEdit::new(&login.password).secure();
            // Saved only after a successful connection: reconnect straight away.
            connect(s);
        }
    });
    #[cfg(target_arch = "wasm32")]
    if let Some(q) = INITIAL_QUERY.lock().ok().and_then(|q| q.clone())
        && !q.is_empty()
    {
        let encoded: String = q
            .chars()
            .map(|c| {
                if c.is_alphanumeric() {
                    c.to_string()
                } else {
                    format!("%{:02X}", c as u32)
                }
            })
            .collect();
        let discover = SCREENS
            .get(usize::from(INITIAL_SCREEN.load(Ordering::Relaxed)))
            .is_some_and(|(_, screen)| *screen == Screen::Discover);
        if discover {
            crate::client::spawn_get(&format!("metadata/movie/search?q={encoded}"), |s, body| {
                crate::apply_metadata_results(s, &body);
            });
        } else {
            crate::client::spawn_get(&format!("search?q={encoded}"), |s, body| {
                crate::apply_search_results(s, &body);
            });
        }
    }
    app.run();
}
