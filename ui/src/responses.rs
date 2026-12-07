//! API responses decoded into [`State`]: each `apply_*` takes the JSON body of one
//! endpoint, as the client's callbacks receive it.

use crate::*;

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

/// Fill the Branding card from `GET /settings/general`.
pub fn apply_general_settings(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    state.server_name.text = v["server_name"].as_str().unwrap_or_default().to_string();
    state.server_slogan.text = v["server_slogan"].as_str().unwrap_or_default().to_string();
    state.login_disclaimer.text = v["login_disclaimer"]
        .as_str()
        .unwrap_or_default()
        .to_string();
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
    state.access_base_url.text = v["base_url"].as_str().unwrap_or_default().to_string();
    state.access_remote_enabled = v["enable_remote_access"].as_bool().unwrap_or(false);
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

/// Fill the buffered log lines from `/api/v1/debug/logs`. A non-admin request
/// gets a JSON error body instead of an array; leave the previous lines in
/// place rather than clearing them on a transient failure.
pub fn apply_logs(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        state.status = value["error"]
            .as_str()
            .unwrap_or("could not load logs")
            .to_string();
        return;
    };
    state.logs = items
        .iter()
        .map(|item| LogRow {
            timestamp: item["timestamp"].as_str().unwrap_or_default().to_string(),
            level: item["level"].as_str().unwrap_or_default().to_string(),
            target: item["target"].as_str().unwrap_or_default().to_string(),
            message: item["message"].as_str().unwrap_or_default().to_string(),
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
