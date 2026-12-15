//! Rune UI for onerarrt.

pub mod catalog;
pub mod client;
pub mod components;
pub mod gallery;
pub mod hls;
pub mod i18n;
pub mod icons;
pub mod player_settings;
#[cfg(not(target_arch = "wasm32"))]
pub mod remote;
pub mod responses;
pub use player_settings::PlayerSettings;
pub mod model;
pub mod screens;
pub mod theme;
pub use model::*;

use catalog::Picture;
use client::Client;
use rune::{Cx, El, ScrollSpec, TextEdit, col, icon, row, text};
use rune_kit::{Kit, Sidebar, SidebarRow, SidebarSection, root};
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
    Episode,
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
const SCREENS: [(&str, Screen); 20] = [
    ("Home", Screen::Home),
    ("Login", Screen::Login),
    ("Library", Screen::Library),
    ("Detail", Screen::ItemDetail),
    ("Seasons", Screen::Seasons),
    ("Episode", Screen::Episode),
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

    /// Watching and browsing the library, versus acquiring, organizing or configuring
    /// it. Drives which nav groups show and what the sidebar's area toggle does; a
    /// server used only as a Jellyfin-compatible backend has nothing to show for
    /// [`Area::Watch`], since playback happens in a real Jellyfin client instead.
    pub fn area(self) -> Area {
        match self {
            Screen::Home
            | Screen::Library
            | Screen::ItemDetail
            | Screen::Seasons
            | Screen::Episode => Area::Watch,
            _ => Area::Manage,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Watch,
    Manage,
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
    /// A TVDB key is set: an alternate to TMDB, selectable per kind.
    pub tvdb: bool,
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
            tvdb: false,
        }
    }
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

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `2026-12-08T12:46:44.0622+00:00` as `8 Dec 2026, 12:46`. An unparsable stamp is shown as is.
pub fn stamp_label(stamp: &str) -> String {
    let Some((year, month, day, hour, minute)) = split_stamp(stamp) else {
        return stamp.to_string();
    };
    let month = MONTHS.get((month - 1) as usize).copied().unwrap_or("");
    format!("{day} {month} {year}, {hour:02}:{minute:02}")
}

/// `2025-11-21` as `21 Nov 2025`. A date TMDB gives in another shape is shown as is.
pub fn date_label(date: &str) -> String {
    let day = date.get(8..10).and_then(|part| part.parse::<i64>().ok());
    let month = date.get(5..7).and_then(|part| part.parse::<i64>().ok());
    let year = date.get(0..4).and_then(|part| part.parse::<i64>().ok());
    let (Some(year), Some(month), Some(day)) = (year, month, day) else {
        return date.to_string();
    };
    let month = MONTHS.get((month - 1) as usize).copied().unwrap_or("");
    format!("{day} {month} {year}")
}

fn split_stamp(stamp: &str) -> Option<(i64, i64, i64, i64, i64)> {
    Some((
        stamp.get(0..4)?.parse().ok()?,
        stamp.get(5..7)?.parse().ok()?,
        stamp.get(8..10)?.parse().ok()?,
        stamp.get(11..13)?.parse().ok()?,
        stamp.get(14..16)?.parse().ok()?,
    ))
}

/// Epoch seconds of an ISO 8601 stamp (`chrono` is not a dependency of the UI crate).
pub fn iso_seconds(stamp: &str) -> Option<i64> {
    let (year, month, day, hour, minute) = split_stamp(stamp)?;
    let second: i64 = stamp.get(17..19)?.parse().ok()?;
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Days since 1970-01-01 for a civil date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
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
static LANG_FROM_URL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SYSTEM_LANG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the address pinned a language (`?lang=fr`), which then wins over the
/// one the server stores.
pub(crate) fn lang_from_url() -> bool {
    LANG_FROM_URL.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the OS or browser named a supported UI language.
pub(crate) fn system_lang() -> bool {
    SYSTEM_LANG.load(std::sync::atomic::Ordering::Relaxed)
}

fn lang_code(lang: i18n::Lang) -> u8 {
    match lang {
        i18n::Lang::En => 0,
        i18n::Lang::Fr => 1,
        i18n::Lang::Es => 2,
        i18n::Lang::De => 3,
    }
}
static INITIAL_QUERY: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static INITIAL_ITEM: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static INITIAL_SECTION: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static INITIAL_GUEST_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// The address named a screen, so the first-run setup does not take over.
static URL_SCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether `?screen=` was in the address that loaded the page.
pub(crate) fn screen_from_url() -> bool {
    URL_SCREEN.load(Ordering::Relaxed)
}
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

/// Refetch the catalog lists.
pub(crate) fn reload_library() {
    crate::client::spawn_get("items?limit=500", |s, body| {
        responses::apply_items(s, &body);
        // A deep link to an item waits for the catalog before opening the player.
        if let Some(id) = s.resume_item.take() {
            screens::player::open(s, id);
        }
        // A deep link to a detail page needs the same catalog, then the item's metadata.
        if matches!(s.screen, Screen::ItemDetail | Screen::Seasons)
            && s.details.is_none()
            && let Some(id) = s.selected_item.clone()
        {
            screens::titles::open_item(s, id);
        }
        // Same for an episode page, which owns its own fetch.
        if s.screen == Screen::Episode
            && s.episode_details.is_none()
            && let Some(id) = s.selected_item.clone()
        {
            screens::titles::open_episode(s, id);
        }
    });
    crate::client::spawn_get("items/latest", |s, body| responses::apply_latest(s, &body));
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
    pub ui_theme: String,
    pub ui_dark: bool,
    pub ui_layout: String,
    /// Which sidebar groups are expanded, in `nav_groups` order.
    pub nav_open: [bool; 3],
    /// The account menu under the toolbar's profile chip.
    pub profile_open: bool,
    /// Whether the Watch bar's search icon has opened into a field.
    pub search_open: bool,
    /// "full" shows Watch and Manage with a toggle; "admin" hides Watch entirely, for a
    /// server whose viewers play through a real Jellyfin client instead of this one.
    pub ui_mode: String,
    pub client: Client,
    pub seq: AtomicU64,
    // data
    pub search_query: String,
    pub search_results: Vec<ReleaseRow>,
    /// Indexer picked on the Search screen. `None` means all of them.
    pub search_indexer: Option<String>,
    /// Media, requests and subtitles matching the Search box, from `/search/all`.
    pub search_media: Vec<LibraryMatch>,
    pub search_requests: Vec<RequestMatch>,
    pub search_subtitles: Vec<SubtitleMatch>,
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
    /// Torrents grabbed by the pipeline, with their state up to the import.
    pub grabs: Vec<GrabRow>,
    /// True once `/items` has answered, so an empty library is not shown while loading.
    pub library_loaded: bool,
    pub tasks: Vec<TaskRow>,
    /// Background jobs the user scheduled by hand, with their cadence and last run.
    pub sched_tasks: Vec<ScheduledTask>,
    pub history: Vec<HistoryRow>,
    /// Buffered server log lines, shown on Settings > Operations.
    pub logs: Vec<LogRow>,
    /// Level filter applied to the last `/api/v1/debug/logs` fetch; empty for all levels.
    pub logs_level: String,
    pub library: Vec<LibraryItem>,
    pub latest: Vec<LibraryItem>,
    pub wanted: Vec<LibraryItem>,
    /// What TMDB knows about the item or series currently open, if it matched one.
    pub details: Option<ItemDetails>,
    /// The same facts for the streaming Home's hero and open tiles, by item id; `None`
    /// while the answer is on its way, so each title is asked for once.
    pub previews: std::collections::HashMap<String, Option<ItemDetails>>,
    /// The Home tile the pointer rests on, as `row:item id` (one title can sit in two rows).
    pub open_tile: Option<String>,
    /// The silent clip playing in the open tile, by the same key. Dropped when it closes.
    pub tile_clip: Option<(String, rune::Player)>,
    /// Which of Home's rotating hero titles shows, counted up without bound (the view takes
    /// it modulo how many there are).
    pub hero_at: usize,
    /// Clock time the current hero title appeared, 0 until `poll` first sees it.
    pub hero_since: f64,
    /// The silent clip playing in the hero, by item id.
    pub hero_clip: Option<(String, rune::Player)>,
    /// Clock time `poll` next looks at the hero; it runs on every animated frame otherwise.
    pub hero_next: f64,
    /// Preview clips stopped for this visit: they kept the page below its frame rate.
    pub clips_off: bool,
    /// The page's scroll offset `poll` last saw, the clock time it last changed, and whether
    /// it has rested since ([`screens::titles::poll_clips`]): clips play only on a still page.
    pub page_y: f32,
    pub page_moved_at: f64,
    pub page_resting: bool,
    /// Where `library`'s pictures are served, built when it loads.
    pub pictures: crate::catalog::Pictures,
    /// Every episode TMDB lists for the series currently open, by season.
    pub series_episodes: Vec<SeasonInfo>,
    /// The season tab last picked, with the series it was picked on.
    pub season_tab: Option<(String, i64)>,
    /// The series title the provider knows, in the viewer's language.
    pub series_title: Option<String>,
    /// What TMDB knows about the episode file currently open on the Episode screen.
    pub episode_details: Option<EpisodeDetails>,
    pub calendar_items: Vec<LibraryItem>,
    pub subtitles: Vec<String>,
    pub subtitle_query: TextEdit,
    pub subtitle_results: Vec<SubtitleHitRow>,
    /// Scored subtitle candidates for the item open on the detail or episode screen.
    pub item_subtitles: Vec<ScoredSubtitle>,
    /// Language code the subtitle search asks for.
    pub subtitle_lang: String,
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
    pub qbit_name: TextEdit,
    pub qbit_url: TextEdit,
    pub qbit_user: TextEdit,
    pub qbit_pass: TextEdit,
    pub qbit_savepath: TextEdit,
    pub qbit_category: TextEdit,
    pub completed_dir: TextEdit,
    pub tmdb_key: TextEdit,
    pub tvdb_key: TextEdit,
    /// The deployment sets the TMDB key in its environment: the settings page must not offer
    /// to replace it.
    pub tmdb_read_only: bool,
    /// The same for TVDB.
    pub tvdb_read_only: bool,
    pub subdl_key: TextEdit,
    pub opensubtitles_key: TextEdit,
    /// A subtitle provider key is saved: the panel will search that provider.
    pub subdl_configured: bool,
    pub opensubtitles_configured: bool,
    /// Which provider matches anime: "tmdb" or "tvdb".
    pub anime_metadata_source: String,
    pub server_name: TextEdit,
    pub server_slogan: TextEdit,
    pub login_disclaimer: TextEdit,
    pub access_listen: TextEdit,
    pub access_allow: TextEdit,
    pub access_proxies: TextEdit,
    pub access_user: TextEdit,
    pub access_pass: TextEdit,
    pub access_base_url: TextEdit,
    /// UI-only: there is no bind-address or network gate tied to this flag.
    pub access_remote_enabled: bool,
    /// Read-only summary: where the settings come from and detected interfaces.
    pub access_info: String,
    /// `instance` from the first `server` event; a different one later means
    /// the server restarted or was updated.
    pub server_instance: String,
    pub server_changed: bool,
    /// Channel picked in Settings > General: "stable" or "dev".
    pub update_channel: String,
    /// Last `GET /update` answer, cleared when the channel changes.
    pub update_info: Option<serde_json::Value>,
    pub update_busy: bool,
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
    /// Quality profile the request form asks for; empty means the server default.
    pub request_profile: String,
    pub indexer_kind: String,
    // admin: users and requests
    pub users: Vec<UserRow>,
    /// The user id selected in the Users screen.
    pub admin_user: String,
    pub user_permissions: Option<UserPermissionsRow>,
    pub user_settings: Option<UserSettingsRow>,
    pub user_quota: Option<UserQuotaRow>,
    pub request_settings: RequestSettingsRow,
    pub profiles: Vec<ProfileInfo>,
    /// Draft of the profile being written in Settings > Quality profiles.
    pub profile_form: ProfileForm,
    // admin: plugins
    pub plugins: Vec<PluginInfo>,
    pub plugin_targets: Vec<PluginTarget>,
    // admin: download clients and torrents
    /// The download client name selected on the Torrents screen.
    pub admin_client: String,
    pub client_health: Option<ClientHealth>,
    pub torrents: Vec<TorrentRow>,
    pub tracker_stats: Vec<TrackerStatRow>,
    pub rss_feeds: Vec<RssFeedRow>,
    pub rss_rules: Vec<RssRuleRow>,
    pub torrent_rules: Vec<TorrentRuleRow>,
    pub rule_run_summary: String,
    // admin: sessions
    pub sessions: Vec<SessionRow>,
    // guest watching
    pub guest: Option<GuestInfo>,
    pub guest_error: String,
    pub guest_links: Vec<GuestLinkRow>,
    pub guest_label: TextEdit,
    pub guest_scope: String,
    pub guest_item_id: String,
    pub guest_hours: TextEdit,
    pub guest_max_uses: TextEdit,
    pub guest_max_per_ip: TextEdit,
    pub guest_created_url: String,
    // admin: editable inputs
    pub new_user: TextEdit,
    pub new_user_password: TextEdit,
    pub new_user_role: String,
    pub quota_limit: TextEdit,
    pub quota_days: TextEdit,
    /// Empty means no quality cap.
    pub max_profile: String,
    pub rss_feed_url: TextEdit,
    pub rss_feed_path: TextEdit,
    pub rss_rule_name: TextEdit,
    pub rule_name: TextEdit,
    pub rule_action: String,
    pub rule_param: TextEdit,
    pub rule_older_than: TextEdit,
    pub rule_completed_before: TextEdit,
    pub rule_seeding_hours: TextEdit,
    pub rule_ratio: TextEdit,
    pub client_webhook_token: String,
    pub client_proxy_url: String,
    pub client_proxy_token: String,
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
            ui_theme: theme::DEFAULT_THEME.to_string(),
            ui_dark: true,
            ui_layout: crate::theme::DEFAULT_LAYOUT.to_string(),
            nav_open: [true; 3],
            profile_open: false,
            search_open: false,
            ui_mode: crate::theme::DEFAULT_MODE.to_string(),
            client: Client::default(),
            seq: std::sync::atomic::AtomicU64::new(0),
            search_query: String::new(),
            search_results: Vec::new(),
            search_indexer: None,
            search_media: Vec::new(),
            search_requests: Vec::new(),
            search_subtitles: Vec::new(),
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
            grabs: Vec::new(),
            library_loaded: false,
            tasks: Vec::new(),
            sched_tasks: Vec::new(),
            history: Vec::new(),
            logs: Vec::new(),
            logs_level: String::new(),
            library: Vec::new(),
            latest: Vec::new(),
            wanted: Vec::new(),
            details: None,
            previews: Default::default(),
            open_tile: None,
            tile_clip: None,
            hero_at: 0,
            hero_since: 0.0,
            hero_clip: None,
            hero_next: 0.0,
            clips_off: false,
            page_y: 0.0,
            page_moved_at: 0.0,
            page_resting: true,
            pictures: Default::default(),
            series_episodes: Vec::new(),
            season_tab: None,
            series_title: None,
            episode_details: None,
            calendar_items: Vec::new(),
            subtitles: Vec::new(),
            subtitle_query: TextEdit::new(""),
            subtitle_results: Vec::new(),
            item_subtitles: Vec::new(),
            subtitle_lang: match INITIAL_LANG.load(std::sync::atomic::Ordering::Relaxed) {
                1 => "fr".to_string(),
                2 => "es".to_string(),
                3 => "de".to_string(),
                _ => "en".to_string(),
            },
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
            selected_item: item.filter(|_| {
                matches!(
                    screen,
                    Screen::ItemDetail | Screen::Seasons | Screen::Episode
                )
            }),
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
            qbit_name: TextEdit::new("qBittorrent"),
            qbit_url: TextEdit::new("http://127.0.0.1:8080"),
            qbit_user: TextEdit::new("admin"),
            qbit_pass: TextEdit::new(""),
            qbit_savepath: TextEdit::new(""),
            qbit_category: TextEdit::new(""),
            completed_dir: TextEdit::new(""),
            tmdb_key: TextEdit::new(""),
            tvdb_key: TextEdit::new(""),
            tmdb_read_only: false,
            tvdb_read_only: false,
            subdl_key: TextEdit::new(""),
            opensubtitles_key: TextEdit::new(""),
            subdl_configured: false,
            opensubtitles_configured: false,
            anime_metadata_source: "tmdb".to_string(),
            server_name: TextEdit::new(""),
            server_slogan: TextEdit::new(""),
            login_disclaimer: TextEdit::new(""),
            access_listen: TextEdit::new("127.0.0.1:8096"),
            access_allow: TextEdit::new(""),
            access_proxies: TextEdit::new(""),
            access_user: TextEdit::new(""),
            access_pass: TextEdit::new(""),
            access_base_url: TextEdit::new(""),
            access_remote_enabled: false,
            access_info: String::new(),
            server_instance: String::new(),
            server_changed: false,
            update_channel: "stable".to_string(),
            update_info: None,
            update_busy: false,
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
            request_profile: String::new(),
            indexer_kind: "torznab".to_string(),
            users: Vec::new(),
            admin_user: String::new(),
            user_permissions: None,
            user_settings: None,
            user_quota: None,
            request_settings: RequestSettingsRow::default(),
            profiles: Vec::new(),
            profile_form: ProfileForm::default(),
            plugins: Vec::new(),
            plugin_targets: Vec::new(),
            admin_client: String::new(),
            client_health: None,
            torrents: Vec::new(),
            tracker_stats: Vec::new(),
            rss_feeds: Vec::new(),
            rss_rules: Vec::new(),
            torrent_rules: Vec::new(),
            rule_run_summary: String::new(),
            sessions: Vec::new(),
            guest: None,
            guest_error: INITIAL_GUEST_ERROR
                .lock()
                .ok()
                .and_then(|e| e.clone())
                .unwrap_or_default(),
            guest_links: Vec::new(),
            guest_label: TextEdit::new(""),
            guest_scope: "library".to_string(),
            guest_item_id: String::new(),
            guest_hours: TextEdit::new("24"),
            guest_max_uses: TextEdit::new("1"),
            guest_max_per_ip: TextEdit::new("1"),
            guest_created_url: String::new(),
            new_user: TextEdit::new(""),
            new_user_password: TextEdit::new(""),
            new_user_role: "user".to_string(),
            quota_limit: TextEdit::new(""),
            quota_days: TextEdit::new(""),
            max_profile: String::new(),
            rss_feed_url: TextEdit::new(""),
            rss_feed_path: TextEdit::new(""),
            rss_rule_name: TextEdit::new(""),
            rule_name: TextEdit::new(""),
            rule_action: "pause".to_string(),
            rule_param: TextEdit::new(""),
            rule_older_than: TextEdit::new(""),
            rule_completed_before: TextEdit::new(""),
            rule_seeding_hours: TextEdit::new(""),
            rule_ratio: TextEdit::new(""),
            client_webhook_token: String::new(),
            client_proxy_url: String::new(),
            client_proxy_token: String::new(),
        }
    }
}

impl State {
    /// Open a movie's page, or its series page for an episode.
    /// The poster for a library item, when TMDB can provide one.
    pub fn poster(&self, item: &LibraryItem) -> Option<String> {
        self.picture(item, Picture::Poster)
    }

    /// The backdrop for a library item as canvas pixels, for the hero banner, when TMDB can
    /// provide one.
    pub fn backdrop(&self, item: &LibraryItem) -> Option<rune::Pixels> {
        let url = self.picture(item, Picture::Backdrop)?;
        crate::catalog::backdrop::pixels(&format!("{url}?size=w1280"))
    }

    /// A small copy of `item`'s backdrop, for the ambient wash that only averages it: reading
    /// back and averaging the hero's own picture took tens of milliseconds, a dropped frame on
    /// every hero turn.
    pub fn wash(&self, item: &LibraryItem) -> Option<rune::Pixels> {
        let url = self.picture(item, Picture::Backdrop)?;
        crate::catalog::backdrop::pixels(&format!("{url}?size=w300"))
    }

    /// `item`'s TMDB logo, when TMDB can provide one; blank until it arrives or if it has none.
    pub fn logo(&self, item: &LibraryItem) -> Option<rune::Pixels> {
        crate::catalog::backdrop::pixels(&self.picture(item, Picture::Logo)?)
    }

    /// The landscape still for a library item's wide tile, when TMDB can provide one.
    pub fn still(&self, item: &LibraryItem) -> Option<String> {
        self.picture(item, Picture::Backdrop)
    }

    /// Where the server serves `item`'s `picture`, when TMDB can provide one.
    fn picture(&self, item: &LibraryItem, picture: Picture) -> Option<String> {
        self.caps.tmdb.then(|| self.pictures.url(&item.id, picture))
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
    let kit: Kit = theme::kit(&state.ui_theme, state.ui_dark);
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

    if !state.guest_error.is_empty() {
        return crate::screens::guest::error_view(state, cx, &kit);
    }
    if state.guest.is_some() {
        return crate::screens::guest::shell(state, cx, &kit);
    }

    let area = state.screen.area();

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
        Screen::Episode => episode::view(state, cx, &kit),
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

    // The streaming Home, Library and title pages run edge to edge: no width cap, no padding,
    // no page title; their hero and rows set their own gutter.
    let full_bleed = titles::streaming(state)
        && match screen {
            Screen::Home | Screen::ItemDetail | Screen::Seasons => true,
            Screen::Library => titles::browsing(state),
            _ => false,
        };
    let mut content = col().w_full().gap(20.0);
    if !full_bleed {
        content = content.max_w(tokens::CONTENT_MAX_W);
    }
    // Every screen writes its last answer or failure to `status`; show it rather than
    // letting the message vanish behind the next one.
    if !state.status.trim().is_empty() {
        content = content.child(components::status_banner(
            &kit,
            state.lang,
            &state.status,
            |s: &mut State| s.status.clear(),
        ));
    }
    // A silent failure is the most expensive kind: put the ones the user can fix in
    // front of them, on every screen, until they are gone.
    if let Some(attention) = attention_strip(state, &kit) {
        content = content.child(attention);
    }
    // A movie or series page is titled by the item itself.
    if !full_bleed
        && !matches!(
            screen,
            Screen::ItemDetail | Screen::Seasons | Screen::Episode
        )
    {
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
        .padding(if full_bleed { 0.0 } else { tokens::SPACE_4 })
        .fill(kit.c.bg_base)
        .items_center()
        .role("main")
        .label("Content")
        .scroll(ScrollSpec::default())
        .on_scroll_offset(crate::screens::titles::page_scrolled);
    if state.server_changed {
        main = main.child(components::reload_banner(&kit, |_: &mut State| {
            crate::client::reload_page()
        }));
    }
    let main = main.child(content);

    match area {
        Area::Watch => {
            let mut layer = Vec::new();
            let bar = toolbars::watch(&kit, state, &mut layer);
            // The bar floats over the page, so the hero and its wash run up under it.
            root(
                col()
                    .w_full()
                    .h_full()
                    .child(main.pt(toolbars::WATCH_BAR_H))
                    .child(bar.pin(Some(0.0), Some(0.0), Some(0.0), None)),
                layer,
            )
        }
        Area::Manage => {
            let mut layer = Vec::new();
            let bar = toolbars::manage(&kit, state, &mut layer);
            root(
                row()
                    .w_full()
                    .h_full()
                    .child(manage_sidebar(&kit, state))
                    .child(col().w_full().h_full().grow(1.0).child(bar).child(main)),
                layer,
            )
        }
    }
}

/// The admin sidebar: rune-kit's own furniture, so groups, icons, the active row and
/// collapsing behave the same as every other rune surface. The footer switches back to
/// Watch when the server also watches here (hidden in admin-only mode, since Watch is
/// unreachable from normal nav then).
fn manage_sidebar(kit: &Kit, state: &State) -> El {
    let mut sidebar = Sidebar::new()
        .label("Main navigation")
        .inset(10.0)
        .row_gap(2.0)
        .header(sidebar_brand(state, kit));
    for (index, (title, items)) in nav_groups().iter().enumerate() {
        let open = state.nav_open.get(index).copied().unwrap_or(true);
        sidebar = sidebar.section(
            SidebarSection::new(*title)
                .collapsed(!open)
                .on_toggle(move |s: &mut State, _| {
                    if let Some(open) = s.nav_open.get_mut(index) {
                        *open = !*open;
                    }
                })
                .rows(
                    items
                        .iter()
                        .filter(|item| state.available(item.1))
                        .map(|item| nav_row(kit, state, item.0, item.1)),
                ),
        );
    }
    if state.ui_mode == "full" {
        sidebar = sidebar.footer(
            SidebarRow::new("Watch")
                .icon(&icons::PLAY)
                .on_select(|s: &mut State, _| s.screen = Screen::Home)
                .build(kit),
        );
    }
    col()
        .w(tokens::SIDEBAR_W)
        .h_full()
        .fill(kit.c.layer_01)
        .child(sidebar.build(kit))
}

/// The name, plus what the library holds: one number tells a new user the scan worked.
fn sidebar_brand(state: &State, kit: &Kit) -> El {
    let name = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(icon(&icons::PLAY, 16.0).color(kit.c.text_accent))
        .child(
            text("onerarrt".to_string())
                .font(kit.ty.body_medium)
                .color(kit.c.text_base),
        );
    // Count what the user sees as one title, the same grouping the Library grid uses,
    // so the sidebar and the "74 titles" line under the grid never disagree.
    let titles = crate::catalog::entries(&state.library).len();
    if !state.library_loaded || titles == 0 {
        return name;
    }
    let count = i18n::t(state.lang, "{n} titles").replace("{n}", &titles.to_string());
    let mut block = col()
        .w_full()
        .gap(2.0)
        .child(name)
        .child(text(count).font(kit.ty.text_xsmall).color(kit.c.text_faint));
    if let Some(activity) = activity_line(state, kit) {
        block = block.child(activity);
    }
    block
}

/// A grab that has not reached a final state yet.
fn is_in_flight(state: &str) -> bool {
    !matches!(state, "imported" | "failed" | "skipped")
}

/// What the pipeline is doing right now, so a user never wonders whether a request
/// was picked up. Empty when nothing is running.
fn activity_line(state: &State, kit: &Kit) -> Option<El> {
    let active = state
        .downloads
        .iter()
        .filter(|d| d.progress > 0.0 && d.progress < 1.0)
        .count();
    // Grabs on their way in count as waiting: they are the pipeline's own queue and
    // they show up even when no download client is connected.
    let waiting = state.downloads.iter().filter(|d| d.progress <= 0.0).count()
        + state
            .grabs
            .iter()
            .filter(|g| is_in_flight(&g.state))
            .count();
    let mut parts: Vec<String> = Vec::new();
    if active > 0 {
        let key = if active == 1 {
            "1 download running"
        } else {
            "{n} downloads running"
        };
        parts.push(i18n::t(state.lang, key).replace("{n}", &active.to_string()));
    }
    if waiting > 0 {
        let key = if waiting == 1 {
            "1 waiting"
        } else {
            "{n} waiting"
        };
        parts.push(i18n::t(state.lang, key).replace("{n}", &waiting.to_string()));
    }
    if parts.is_empty() {
        return None;
    }
    Some(
        text(parts.join(" · "))
            .font(kit.ty.text_xsmall)
            .color(kit.c.text_accent),
    )
}

fn nav_row(kit: &Kit, state: &State, label: &'static str, screen: Screen) -> El {
    SidebarRow::new(i18n::t(state.lang, label))
        .icon(nav_icon(screen))
        .selected(state.screen == screen)
        .on_select(move |s: &mut State, _| s.screen = screen)
        .build(kit)
}

fn nav_icon(screen: Screen) -> &'static rune::Icon {
    match screen {
        Screen::Home => &icons::HOME,
        Screen::ItemDetail | Screen::Library => &icons::FILM,
        Screen::Seasons => &icons::SERIES,
        Screen::Episode => &icons::SERIES,
        Screen::Search => &icons::SEARCH,
        Screen::Discover => &icons::COMPASS,
        Screen::Calendar => &icons::CALENDAR,
        Screen::Wanted => &icons::MAGNET,
        Screen::Subtitles => &icons::SUBTITLES,
        Screen::Collections => &icons::STACK,
        Screen::Studios => &icons::BUILDING,
        Screen::ImportLists => &icons::LIST,
        Screen::Downloads => &icons::DOWNLOAD,
        Screen::Requests => &icons::INBOX,
        Screen::Tasks => &icons::CHECKLIST,
        Screen::History => &icons::CLOCK,
        Screen::Settings | Screen::Setup => &icons::SLIDERS,
        Screen::Login => &icons::USER,
    }
}

/// Nav groups for the Manage sidebar. Watch has no sidebar of its own: see
/// [`toolbars::watch`].
fn nav_groups() -> [(&'static str, &'static [(&'static str, Screen)]); 3] {
    [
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

/// What is broken and can be fixed from the interface right now.
fn attention_strip(state: &State, kit: &Kit) -> Option<El> {
    let lang = state.lang;
    let failed = state
        .grabs
        .iter()
        .filter(|g| g.state.eq_ignore_ascii_case("failed"))
        .count();
    if failed > 0 {
        let message = if failed == 1 {
            i18n::t(lang, "1 grab failed")
        } else {
            i18n::t(lang, "{n} grabs failed").replace("{n}", &failed.to_string())
        };
        return Some(components::attention_banner(
            kit,
            lang,
            &message,
            &i18n::t(lang, "Open downloads"),
            |s: &mut State| s.screen = Screen::Downloads,
        ));
    }
    if let Some(days) = state.stats.days_since_scan.filter(|d| *d >= 7) {
        let message = i18n::t(lang, "No scan for {n} days").replace("{n}", &days.to_string());
        let started = i18n::t(lang, "Scan started");
        return Some(components::attention_banner(
            kit,
            lang,
            &message,
            &i18n::t(lang, "Run a scan"),
            move |s: &mut State| {
                let started = started.clone();
                crate::client::spawn_post_json("scan", "{}".to_string(), move |s, _| {
                    s.status = started.clone();
                });
            },
        ));
    }
    if !state.caps.tmdb && !matches!(state.screen, Screen::Settings | Screen::Setup) {
        return Some(components::attention_banner(
            kit,
            lang,
            &i18n::t(
                lang,
                "No TMDB key yet: no synopsis, poster or cast for new titles.",
            ),
            &i18n::t(lang, "Add a key"),
            |s: &mut State| s.screen = Screen::Settings,
        ));
    }
    None
}

pub(crate) fn page_title(s: Screen) -> &'static str {
    match s {
        Screen::Login => "Login",
        Screen::Home => "Home",
        Screen::Library => "Library",
        Screen::ItemDetail => "Item details",
        Screen::Seasons => "Seasons",
        Screen::Episode => "Episode",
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

pub(crate) fn page_subtitle(s: Screen) -> &'static str {
    match s {
        Screen::Login => "Sign in to your library",
        Screen::Home => "Continue watching and recently added",
        Screen::Library => "Browse your media",
        Screen::ItemDetail => "Item details and playback options",
        Screen::Seasons => "Seasons and episodes",
        Screen::Episode => "Episode details",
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

/// The app's per-frame callback: it runs on every animated frame and every frame a clip plays,
/// so its work must not grow with the library (`tests/frame_budget.rs` holds it to that).
pub fn poll(state: &mut State, clock: f64, tx: &mut rune::Tx) -> bool {
    let searched = crate::screens::library::poll_remote_search(state, clock, tx);
    let scrolled = crate::screens::titles::poll_clips(state, clock, tx);
    let hero = crate::screens::titles::poll_hero(state, clock, tx);
    let seasons = crate::screens::seasons::poll(state, tx);
    poll_player(state, clock, tx) || searched || hero || scrolled || seasons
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
    if let Some(item) = state.selected_item.as_deref().filter(|_| {
        matches!(
            state.screen,
            Screen::ItemDetail | Screen::Seasons | Screen::Episode
        )
    }) {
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

/// Fetch only what a guest shell needs, then the scoped catalog.
pub fn load_guest_data() {
    crate::client::spawn_get("capabilities", |s, body| {
        crate::responses::apply_capabilities(s, &body);
    });
    crate::client::spawn_get("player-settings?user=default", |s, body| {
        crate::responses::apply_player_settings(s, &body);
    });
    reload_library();
    crate::client::spawn_get("items/latest", |s, body| {
        crate::responses::apply_latest(s, &body);
    });
}

/// Everything the app shows, fetched once at start (web) or once connected (native).
pub fn load_all() {
    crate::client::spawn_get("player-settings?user=default", |s, body| {
        crate::responses::apply_player_settings(s, &body);
    });
    crate::client::spawn_get("system/performance", |s, body| {
        crate::responses::apply_performance(s, &body);
    });
    crate::client::spawn_get("capabilities", |s, body| {
        crate::responses::apply_capabilities(s, &body);
        if s.caps.media {
            crate::client::spawn_get("settings/transcode", |s, body| {
                crate::screens::settings::apply_transcode(s, &body);
            });
            crate::client::spawn_get("settings/metadata", |s, body| {
                crate::responses::apply_metadata_settings(s, &body);
            });
        }
        if !s.caps.arr {
            return;
        }
        crate::client::spawn_get("indexers", |s, body| {
            crate::responses::apply_indexers(s, &body);
        });
        crate::client::spawn_get("download-clients", |s, body| {
            crate::responses::apply_download_clients(s, &body);
        });
        crate::client::spawn_get("profiles", |s, body| {
            crate::responses::apply_profiles(s, &body);
        });
        crate::client::spawn_get("requests", |s, body| {
            crate::responses::apply_requests(s, &body);
        });
        crate::client::spawn_get("import-lists", |s, body| {
            crate::responses::apply_import_lists(s, &body);
        });
        crate::client::spawn_get("downloads", |s, body| {
            crate::responses::apply_downloads(s, &body);
        });
        crate::client::spawn_get("grabs", |s, body| {
            crate::responses::apply_grabs(s, &body);
        });
        crate::client::spawn_get("wanted", |s, body| {
            crate::responses::apply_wanted(s, &body);
        });
    });
    crate::client::spawn_get("settings/access", |s, body| {
        crate::responses::apply_access(s, &body);
    });
    crate::client::spawn_get("settings/general", |s, body| {
        crate::responses::apply_general_settings(s, &body);
    });
    crate::client::spawn_get("confirmations", |s, body| {
        crate::responses::apply_confirmations(s, &body);
    });
    reload_library();
    crate::client::spawn_get("tasks", |s, body| {
        crate::responses::apply_tasks(s, &body);
    });
    crate::client::spawn_get("scheduled-tasks", |s, body| {
        crate::responses::apply_scheduled_tasks(s, &body);
    });
    crate::client::spawn_get("history", |s, body| {
        crate::responses::apply_history(s, &body);
    });
    crate::client::spawn_get("stats", |s, body| {
        crate::responses::apply_stats(s, &body);
    });
    crate::client::spawn_get("subtitles", |s, body| {
        crate::responses::apply_subtitles(s, &body);
    });
    crate::client::spawn_get("collections", |s, body| {
        crate::responses::apply_collections(s, &body);
    });
    crate::client::spawn_get("studios", |s, body| {
        crate::responses::apply_studios(s, &body);
    });
    crate::client::spawn_get("calendar", |s, body| {
        crate::responses::apply_calendar(s, &body);
    });
    crate::client::spawn_get("roots", |s, body| {
        crate::responses::apply_roots(s, &body);
    });
    crate::client::spawn_get("free-space", |s, body| {
        crate::responses::apply_free_space(s, &body);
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
            EVENTS.call_once(|| crate::client::subscribe_events(responses::apply_event));
            load_all();
        }
        Err(error) => s.status = error,
    });
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    #[cfg(target_arch = "wasm32")]
    disable_async_pipeline_warm();
    // A software WebGL2 adapter (RDP, VM) has no WebGPU adapter, and asking
    // WebGPU first only logs "No available adapters." before the WebGL2
    // fallback. Skip the WebGPU probe when the GL renderer is software.
    #[cfg(target_arch = "wasm32")]
    {
        let _ = js_sys::eval(
            r#"(() => {
  try {
    const c = document.createElement('canvas');
    const gl = c.getContext('webgl2');
    if (!gl) return;
    const ext = gl.getExtension('WEBGL_debug_renderer_info');
    const info = ext
      ? String(gl.getParameter(ext.UNMASKED_RENDERER_WEBGL))
      : String(gl.getParameter(gl.RENDERER));
    if (/swiftshader|llvmpipe|lavapipe|mesa offscreen|microsoft basic render driver|software/i.test(info)) {
      globalThis.__runeForceWebGL = true;
    }
  } catch (e) {}
})()"#,
        );
    }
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
                && k == "guest_error"
                && let Ok(mut slot) = INITIAL_GUEST_ERROR.lock()
            {
                *slot = Some(v.replace('+', " ").replace("%20", " "));
            }
            if let Some((k, v)) = pair.split_once('=')
                && k == "lang"
                && let Some(lang) = i18n::Lang::from_code(v)
            {
                LANG_FROM_URL.store(true, std::sync::atomic::Ordering::Relaxed);
                INITIAL_LANG.store(lang_code(lang), std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
    // No explicit language in the address: start from the OS language list
    // (Windows/macOS/Linux) or the browser's preferred languages on web. A
    // saved server preference still wins when it loads.
    if INITIAL_LANG.load(Ordering::Relaxed) == 0
        && let Some(code) = rune::system_languages()
            .iter()
            .find_map(|tag| i18n::Lang::from_code(tag).map(lang_code))
    {
        SYSTEM_LANG.store(true, std::sync::atomic::Ordering::Relaxed);
        INITIAL_LANG.store(code, std::sync::atomic::Ordering::Relaxed);
    }
    let app = rune::App::new(rune::AppSpec {
        poll: Some(poll),
        on_key: Some(shortcuts),
        setup: Some(|_, waker| crate::catalog::backdrop::setup(waker)),
        ..rune::AppSpec::new("onerarrt", (1200.0, 800.0), State::default, view)
    });
    // Accept software/fallback web adapters too: the CPU 2D canvas misses the
    // Home shelf tiles in RDP and VM browsers that only expose a Basic Render
    // Driver, while software WebGL2 draws them.
    #[cfg(target_arch = "wasm32")]
    let app = app.cpu_first(rune::CpuFirst::Gpu);
    set_handle(app.handle());
    #[cfg(target_arch = "wasm32")]
    {
        let guest_url = format!("guest?seq={}", js_sys::Date::now() as u64);
        crate::client::spawn_get(&guest_url, |s, body| {
            crate::responses::apply_guest(s, &body);
        });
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
                crate::responses::apply_metadata_results(s, &body);
            });
        } else {
            // A shared link like `?screen=Search&q=aftersun` fills the box and runs
            // both searches, the same as typing the title.
            with_handle({
                let q = q.clone();
                move |s| s.search_edit = TextEdit::new(&q)
            });
            crate::client::spawn_get(&format!("search?q={encoded}"), |s, body| {
                crate::responses::apply_search_results(s, &body);
            });
            crate::client::spawn_get(&format!("search/all?q={encoded}"), |s, body| {
                crate::responses::apply_search_all(s, &body);
            });
        }
    }
    app.run();
}

// No-op on every target except Android, where it exports the `JNI_OnLoad` that
// `dev.rune.RuneView` loads via `System.loadLibrary` (see `ui/android/`).
rune::android_main!(start);
