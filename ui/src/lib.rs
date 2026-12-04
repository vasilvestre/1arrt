//! Rune UI for onerarrt.

pub mod client;
pub mod components;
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
    Login,
    Home,
    Library,
    ItemDetail,
    Seasons,
    Search,
    Discover,
    Calendar,
    Downloads,
    Requests,
    Settings,
    Tasks,
    Player,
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
}

impl LibraryItem {
    /// Year as text, or `Unknown` when the index has no year.
    pub fn year_label(&self) -> String {
        self.year
            .map(|year| year.to_string())
            .unwrap_or_else(|| "Unknown".to_string())
    }

    /// Human readable size, for example `1.5 GB`.
    pub fn size_label(&self) -> String {
        format_size(self.size)
    }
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
static INITIAL_QUERY: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[cfg(target_arch = "wasm32")]
thread_local! {
    static HANDLE: std::cell::RefCell<Option<rune::AppHandle<State>>> = const { std::cell::RefCell::new(None) };
}

pub fn set_handle(handle: rune::AppHandle<State>) {
    #[cfg(target_arch = "wasm32")]
    HANDLE.with(|h| *h.borrow_mut() = Some(handle));
    #[cfg(not(target_arch = "wasm32"))]
    let _ = handle;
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
    state.discover_results = items
        .iter()
        .map(|item| MetadataRow {
            title: item["title"].as_str().unwrap_or("Untitled").to_string(),
            year: item["year"].as_i64().map(|year| year as i32),
            overview: item["overview"].as_str().unwrap_or_default().to_string(),
            poster_url: item["poster"]["url"].as_str().map(str::to_string),
            tmdb_id: item["ids"]["tmdb"].as_i64(),
        })
        .collect();
    state.status = format!("{} metadata results", state.discover_results.len());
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
        })
        .collect()
}

/// Fill the library grid from `/api/v1/items`.
pub fn apply_items(state: &mut State, body: &str) {
    state.library = parse_items(body);
}

/// Fill the recently added shelf from `/api/v1/items/latest`.
pub fn apply_latest(state: &mut State, body: &str) {
    state.latest = parse_items(body);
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
    let _ = f;
}

pub struct State {
    pub screen: Screen,
    pub client: Client,
    pub seq: AtomicU64,
    // data
    pub search_query: String,
    pub search_results: Vec<ReleaseRow>,
    pub discover_results: Vec<MetadataRow>,
    pub confirmations: Vec<ConfirmationRow>,
    pub requests: Vec<RequestRow>,
    pub indexers: Vec<String>,
    pub download_clients: Vec<String>,
    pub indexer_form: IndexerForm,
    pub downloads: Vec<DownloadRow>,
    pub tasks: Vec<TaskRow>,
    pub library: Vec<LibraryItem>,
    pub latest: Vec<LibraryItem>,
    pub stats: Stats,
    pub library_filter: String,
    pub status: String,
    // editable inputs (TextEdit keeps editor state across frames)
    pub login_user: TextEdit,
    pub login_pass: TextEdit,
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
    pub request_title: TextEdit,
    pub request_year: TextEdit,
    pub request_kind: String,
    pub indexer_kind: String,
}

impl Default for State {
    fn default() -> Self {
        let screen = match INITIAL_SCREEN.load(std::sync::atomic::Ordering::Relaxed) {
            1 => Screen::Home,
            2 => Screen::Library,
            3 => Screen::ItemDetail,
            4 => Screen::Seasons,
            5 => Screen::Search,
            6 => Screen::Calendar,
            7 => Screen::Downloads,
            8 => Screen::Requests,
            9 => Screen::Settings,
            10 => Screen::Tasks,
            11 => Screen::Player,
            12 => Screen::Discover,
            _ => Screen::Login,
        };
        Self {
            screen,
            client: Client::default(),
            seq: std::sync::atomic::AtomicU64::new(0),
            search_query: String::new(),
            search_results: Vec::new(),
            discover_results: Vec::new(),
            confirmations: Vec::new(),
            requests: Vec::new(),
            indexers: Vec::new(),
            download_clients: Vec::new(),
            indexer_form: IndexerForm::default(),
            downloads: Vec::new(),
            tasks: Vec::new(),
            library: Vec::new(),
            latest: Vec::new(),
            stats: Stats::default(),
            library_filter: "All".to_string(),
            status: String::new(),
            login_user: TextEdit::new(""),
            login_pass: TextEdit::new("").secure(),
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
            request_title: TextEdit::new(""),
            request_year: TextEdit::new(""),
            request_kind: "movie".to_string(),
            indexer_kind: "torznab".to_string(),
        }
    }
}

impl State {
    pub fn next(&self) -> u64 {
        self.seq.fetch_add(1, Ordering::SeqCst) + 1
    }
}

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let _ = cx.system_dark();
    let kit: Kit = theme::kit(true);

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
        .child(brand);
    for (title, items) in nav_groups() {
        sidebar = sidebar.child(nav_group(&kit, state, title, items));
    }

    let body = match state.screen {
        Screen::Login => login::view(state, cx, &kit),
        Screen::Home => home::view(state, cx, &kit),
        Screen::Library => library::view(state, cx, &kit),
        Screen::ItemDetail => detail::view(state, cx, &kit),
        Screen::Seasons => seasons::view(state, cx, &kit),
        Screen::Search => search::view(state, cx, &kit),
        Screen::Discover => discover::view(state, cx, &kit),
        Screen::Calendar => calendar::view(state, cx, &kit),
        Screen::Downloads => downloads::view(state, cx, &kit),
        Screen::Requests => requests::view(state, cx, &kit),
        Screen::Settings => settings::view(state, cx, &kit),
        Screen::Tasks => tasks::view(state, cx, &kit),
        Screen::Player => player::view(state, cx, &kit),
    };

    let content = col()
        .w_full()
        .max_w(tokens::CONTENT_MAX_W)
        .gap(20.0)
        .child(components::page_header(
            &kit,
            page_title(state.screen),
            page_subtitle(state.screen),
        ))
        .child(body);

    let main = col()
        .w_full()
        .h_full()
        .grow(1.0)
        .padding(tokens::SPACE_4)
        .fill(kit.c.bg_base)
        .scroll(ScrollSpec::default())
        .child(content);

    row().w_full().h_full().child(sidebar).child(main)
}

fn nav_groups() -> [(&'static str, &'static [(&'static str, Screen)]); 4] {
    [
        (
            "Library",
            &[("Home", Screen::Home), ("Library", Screen::Library)],
        ),
        (
            "Discover",
            &[
                ("Discover", Screen::Discover),
                ("Search", Screen::Search),
                ("Calendar", Screen::Calendar),
            ],
        ),
        (
            "Activity",
            &[
                ("Downloads", Screen::Downloads),
                ("Requests", Screen::Requests),
                ("Tasks", Screen::Tasks),
            ],
        ),
        (
            "System",
            &[
                ("Settings", Screen::Settings),
                ("Player", Screen::Player),
                ("Login", Screen::Login),
            ],
        ),
    ]
}

fn nav_group(kit: &Kit, state: &State, title: &str, items: &[(&str, Screen)]) -> El {
    let mut group = col().gap(6.0).w_full().mt(tokens::SPACE_2).child(
        text(title.to_uppercase())
            .font(kit.ty.small)
            .color(kit.c.text_faint),
    );
    for &(label, screen) in items {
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
        Screen::Downloads => "Downloads",
        Screen::Requests => "Requests",
        Screen::Settings => "Settings",
        Screen::Tasks => "Tasks",
        Screen::Player => "Player",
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
        Screen::Downloads => "Active download queue",
        Screen::Requests => "Request new media",
        Screen::Settings => "Configure indexers, clients and roots",
        Screen::Tasks => "Scheduled background tasks",
        Screen::Player => "Playback",
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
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
                let idx = match v {
                    "Home" => 1,
                    "Library" => 2,
                    "Detail" => 3,
                    "Seasons" => 4,
                    "Search" => 5,
                    "Discover" => 12,
                    "Calendar" => 6,
                    "Downloads" => 7,
                    "Requests" => 8,
                    "Settings" => 9,
                    "Tasks" => 10,
                    "Player" => 11,
                    _ => 0,
                };
                INITIAL_SCREEN.store(idx, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
    let app = rune::App::new(rune::AppSpec::new(
        "onerarrt",
        (1200.0, 800.0),
        State::default,
        view,
    ));
    set_handle(app.handle());
    #[cfg(target_arch = "wasm32")]
    crate::client::spawn_get("indexers", |s, body| {
        crate::apply_indexers(s, &body);
    });
    #[cfg(target_arch = "wasm32")]
    crate::client::spawn_get("download-clients", |s, body| {
        crate::apply_download_clients(s, &body);
    });
    #[cfg(target_arch = "wasm32")]
    crate::client::spawn_get("confirmations", |s, body| {
        crate::apply_confirmations(s, &body);
    });
    #[cfg(target_arch = "wasm32")]
    crate::client::spawn_get("requests", |s, body| {
        crate::apply_requests(s, &body);
    });
    #[cfg(target_arch = "wasm32")]
    crate::client::spawn_get("items?limit=500", |s, body| {
        crate::apply_items(s, &body);
    });
    #[cfg(target_arch = "wasm32")]
    crate::client::spawn_get("items/latest", |s, body| {
        crate::apply_latest(s, &body);
    });
    #[cfg(target_arch = "wasm32")]
    crate::client::spawn_get("tasks", |s, body| {
        crate::apply_tasks(s, &body);
    });
    #[cfg(target_arch = "wasm32")]
    crate::client::spawn_get("stats", |s, body| {
        crate::apply_stats(s, &body);
    });
    #[cfg(target_arch = "wasm32")]
    crate::client::spawn_get("downloads", |s, body| {
        crate::apply_downloads(s, &body);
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
        let discover = INITIAL_SCREEN.load(std::sync::atomic::Ordering::Relaxed) == 12;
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
