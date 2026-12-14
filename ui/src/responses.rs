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
            state.status.clear();
        }
    } else {
        state.status = "Search failed. Check the indexers in Settings.".to_string();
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
    state.ui_theme = v["ui_theme"]
        .as_str()
        .filter(|name| crate::theme::THEMES.contains(name))
        .unwrap_or(crate::theme::DEFAULT_THEME)
        .to_string();
    state.ui_dark = v["ui_appearance"].as_str() != Some("light");
    state.ui_layout = v["ui_layout"]
        .as_str()
        .filter(|name| crate::theme::LAYOUTS.contains(name))
        .unwrap_or(crate::theme::DEFAULT_LAYOUT)
        .to_string();
    state.ui_mode = v["ui_mode"]
        .as_str()
        .filter(|name| crate::theme::MODES.contains(name))
        .unwrap_or(crate::theme::DEFAULT_MODE)
        .to_string();
    // Follow the language this server was last set to, unless the address itself
    // pins one (`?lang=fr`), which always wins for that link.
    if !crate::lang_from_url()
        && let Some(lang) = i18n::Lang::from_code(v["ui_language"].as_str().unwrap_or_default())
    {
        state.lang = lang;
        // Subtitle searches start in the language the viewer reads the interface in.
        state.subtitle_lang = lang.code().to_string();
    }
    // Admin-only servers have nothing to watch here: land on Manage instead of the
    // default Home, unless the address itself asked for a screen.
    if state.ui_mode == "admin" && state.screen == crate::Screen::Home && !crate::screen_from_url()
    {
        state.screen = crate::Screen::Settings;
    }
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
                .map(|r| r["name"].as_str().unwrap_or("client").to_string())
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
        tvdb: value["tvdb_configured"].as_bool().unwrap_or(false),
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
            requested_by: item["requested_by"].as_str().unwrap_or("").to_string(),
            created_at: item["created_at"].as_str().unwrap_or("").to_string(),
            quality_profile_id: item["quality_profile_id"].as_str().map(str::to_string),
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
    state.pictures = state.library[..].into();
    state.library_loaded = true;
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
            provider: item["provider"].as_str().unwrap_or("").to_string(),
            id: item["id"].as_str().unwrap_or("").to_string(),
            language: item["language"].as_str().unwrap_or("en").to_string(),
            title: item["title"].as_str().unwrap_or("").to_string(),
            downloads: item["downloads"].as_i64().unwrap_or(0),
        })
        .collect();
    state.status = format!("{} subtitle results", state.subtitle_results.len());
}

/// Fill the scored candidates from `/api/v1/items/{id}/subtitles/search`.
pub fn apply_item_subtitles(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(hits) = value["hits"].as_array() else {
        return;
    };
    state.item_subtitles = hits
        .iter()
        .map(|hit| crate::ScoredSubtitle {
            provider: text_field(hit, "provider").unwrap_or_default(),
            id: text_field(hit, "id").unwrap_or_default(),
            language: text_field(hit, "language").unwrap_or_default(),
            release: text_field(hit, "release")
                .or_else(|| text_field(hit, "title"))
                .unwrap_or_default(),
            downloads: hit["downloads"].as_i64().unwrap_or(0),
            score: hit["score"].as_u64().unwrap_or(0) as u32,
            resolution: text_field(&hit["parts"], "resolution").unwrap_or_default(),
            source: text_field(&hit["parts"], "source").unwrap_or_default(),
            group: text_field(&hit["parts"], "group").unwrap_or_default(),
            fps: hit["parts"]["fps"].as_f64(),
            same_resolution: hit["match"]["resolution"].as_bool(),
            same_source: hit["match"]["source"].as_bool(),
            same_group: hit["match"]["group"].as_bool().unwrap_or(false),
            same_fps: hit["match"]["fps"].as_bool(),
            hearing_impaired: hit["hearing_impaired"].as_bool().unwrap_or(false),
            machine_translated: hit["machine_translated"].as_bool().unwrap_or(false),
        })
        .collect();
    state.status.clear();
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

/// `/api/v1/settings/metadata`: TVDB's connected state and the anime provider choice.
/// TMDB's own connected state already comes from `/capabilities`.
pub fn apply_metadata_settings(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    state.caps.tvdb = value["tvdb_configured"].as_bool().unwrap_or(false);
    // A key the deployment sets in its environment wins, and the page must not replace it.
    state.tmdb_read_only = value["source"].as_str() == Some("env");
    state.tvdb_read_only = value["tvdb_source"].as_str() == Some("env");
    if let Some(source) = value["anime_metadata_source"].as_str() {
        state.anime_metadata_source = source.to_string();
    }
    state.subdl_configured = value["subdl_configured"].as_bool().unwrap_or(false);
    state.opensubtitles_configured = value["opensubtitles_configured"].as_bool().unwrap_or(false);
}

/// Fill the Detail and Seasons screens from `/api/v1/items/{id}/details`.
pub fn apply_details(state: &mut State, body: &str) {
    state.details = parse_details(body);
}

/// Fill the streaming Home's synopsis and facts for item `id`, from the same endpoint.
pub fn apply_preview(state: &mut State, id: String, body: &str) {
    state
        .previews
        .insert(id, Some(parse_details(body).unwrap_or_default()));
}

fn parse_details(body: &str) -> Option<ItemDetails> {
    let value = serde_json::from_str::<serde_json::Value>(body).ok()?;
    let has_tmdb = !value["tmdb_id"].is_null();
    Some(ItemDetails {
        has_tmdb,
        added_at: text_field(&value, "added_at"),
        quality_profile: text_field(&value, "quality_profile"),
        monitored: value["monitored"].as_bool(),
        title: text_field(&value, "title"),
        overview: text_field(&value, "overview"),
        tagline: text_field(&value, "tagline"),
        genres: strings(&value["genres"]),
        runtime_minutes: value["runtime_minutes"].as_u64().map(|m| m as u32),
        vote_average: value["vote_average"].as_f64().map(|v| v as f32),
        release_date: text_field(&value, "release_date"),
        status: text_field(&value, "status"),
        cast: credits(&value["cast"]),
        crew: credits(&value["crew"]),
    })
}

/// Fill the Episode screen from `/api/v1/items/{id}/episode-details`.
pub fn apply_episode_details(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    state.episode_details = Some(EpisodeDetails {
        has_tmdb: !value["tmdb_id"].is_null(),
        series_title: text_field(&value, "series_title"),
        season: value["season"].as_i64().unwrap_or_default(),
        episode: value["episode"].as_i64().unwrap_or_default(),
        name: text_field(&value, "name"),
        overview: text_field(&value, "overview"),
        air_date: text_field(&value, "air_date"),
        runtime_minutes: value["runtime_minutes"].as_u64().map(|m| m as u32),
        vote_average: value["vote_average"].as_f64().map(|v| v as f32),
        still_url: text_field(&value, "still_url"),
        size: value["size"].as_u64(),
        cast: credits(&value["cast"]),
        crew: credits(&value["crew"]),
    });
}

/// Fill the Seasons screen from `/api/v1/items/{id}/episodes`.
pub fn apply_series_episodes(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(seasons) = value["seasons"].as_array() else {
        return;
    };
    state.series_title = text_field(&value, "title");
    state.series_episodes = seasons
        .iter()
        .map(|season| SeasonInfo {
            season_number: season["season_number"].as_i64().unwrap_or_default(),
            name: text_field(season, "name"),
            overview: text_field(season, "overview"),
            episodes: season["episodes"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|e| EpisodeInfo {
                    episode_number: e["episode_number"].as_i64().unwrap_or_default(),
                    name: e["name"].as_str().unwrap_or_default().to_string(),
                    overview: text_field(e, "overview"),
                    air_date: text_field(e, "air_date"),
                    runtime_minutes: e["runtime_minutes"].as_u64().map(|m| m as u32),
                    still_url: e["still_url"].as_str().map(str::to_string),
                    vote_average: e["vote_average"].as_f64().map(|v| v as f32),
                    on_disk: e["on_disk"].as_bool().unwrap_or(false),
                    size: e["size"].as_u64(),
                })
                .collect(),
        })
        .collect();
}

/// One string field, ignoring empty strings.
fn text_field(value: &serde_json::Value, key: &str) -> Option<String> {
    value[key]
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn strings(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.as_str().map(str::to_string))
        .collect()
}

fn credits(value: &serde_json::Value) -> Vec<Credit> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| Credit {
            name: entry["name"].as_str().unwrap_or_default().to_string(),
            role: text_field(entry, "role").unwrap_or_default(),
            photo_url: entry["photo_url"].as_str().map(str::to_string),
        })
        .filter(|credit| !credit.name.is_empty())
        .collect()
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

/// Fill the user's own scheduled jobs from `/api/v1/scheduled-tasks`.
pub fn apply_scheduled_tasks(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.sched_tasks = items
        .iter()
        .map(|item| ScheduledTask {
            id: item["id"].as_i64().unwrap_or_default(),
            name: item["name"].as_str().unwrap_or("Task").to_string(),
            kind: item["kind"].as_str().unwrap_or_default().to_string(),
            interval_seconds: item["interval_seconds"].as_i64().unwrap_or_default(),
            last_run: item["last_run"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            next_run: item["next_run"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        })
        .collect();
}

/// Fill the cross-media search results from `/api/v1/search/all`.
pub fn apply_search_all(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let field = |key: &str| value[key].as_array().cloned().unwrap_or_default();
    state.search_media = field("items")
        .iter()
        .map(|item| LibraryMatch {
            id: item["id"].as_str().unwrap_or_default().to_string(),
            title: item["title"].as_str().unwrap_or_default().to_string(),
            kind: item["kind"].as_str().unwrap_or_default().to_string(),
            year: item["year"].as_i64().unwrap_or(0) as i32,
        })
        .collect();
    state.search_requests = field("requests")
        .iter()
        .map(|item| RequestMatch {
            title: item["title"].as_str().unwrap_or_default().to_string(),
            kind: item["kind"].as_str().unwrap_or_default().to_string(),
            year: item["year"].as_i64().unwrap_or(0) as i32,
            status: item["status"].as_str().unwrap_or_default().to_string(),
        })
        .collect();
    state.search_subtitles = field("subtitles")
        .iter()
        .map(|item| SubtitleMatch {
            path: item["path"].as_str().unwrap_or_default().to_string(),
            language: item["language"].as_str().unwrap_or_default().to_string(),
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
    settings.metadata_language = value["metadata_language"]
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
        days_since_scan: value["days_since_scan"].as_i64(),
    };
}

/// Fill the download queue from `/api/v1/downloads`.
pub fn apply_grabs(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.grabs = items
        .iter()
        .map(|item| GrabRow {
            title: item["title"].as_str().unwrap_or("").to_string(),
            state: item["state"].as_str().unwrap_or("").to_string(),
            error: item["error"]
                .as_str()
                .filter(|error| !error.trim().is_empty())
                .map(str::to_string),
            progress: item["progress"].as_f64().unwrap_or(0.0),
            created_at: item["created_at"].as_str().unwrap_or("").to_string(),
        })
        .collect();
}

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
                    hash: item["hash"].as_str().unwrap_or("").to_string(),
                    ratio: item["ratio"].as_f64().unwrap_or(0.0),
                    dlspeed: item["dlspeed"].as_u64().unwrap_or(0),
                    seeds: item["seeds"].as_i64().unwrap_or(0),
                    added_on: item["added_on"].as_i64().unwrap_or(0),
                }
            }
        })
        .collect();
}

/// Fill the user list from `GET /users`.
pub fn apply_users(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.users = items
        .iter()
        .map(|u| UserRow {
            id: u["id"].as_str().unwrap_or_default().to_string(),
            name: u["name"].as_str().unwrap_or_default().to_string(),
            role: u["role"].as_str().unwrap_or_default().to_string(),
            auth_source: u["auth_source"].as_str().unwrap_or_default().to_string(),
            has_password: u["has_password"].as_bool().unwrap_or(false),
        })
        .collect();
}

/// Fill one user's permissions from `GET /users/{id}/permissions`.
pub fn apply_user_permissions(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    if !v.is_object() {
        return;
    }
    if v.get("error").is_some() {
        return;
    }
    state.user_permissions = Some(UserPermissionsRow {
        user: v["user"].as_str().unwrap_or_default().to_string(),
        role: v["role"].as_str().unwrap_or_default().to_string(),
        allow_delete_media: v["allow_delete_media"].as_bool().unwrap_or(false),
        allow_download: v["allow_download"].as_bool().unwrap_or(false),
    });
}

/// Fill one user's request settings from `GET`/`POST /users/{id}/settings`.
pub fn apply_user_settings(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    if !v.is_object() {
        return;
    }
    if v.get("error").is_some() {
        return;
    }
    state.user_settings = Some(UserSettingsRow {
        user: v["user"].as_str().unwrap_or_default().to_string(),
        max_rating: v["max_rating"].as_str().map(str::to_string),
        can_request: v["can_request"].as_bool().unwrap_or(false),
        can_request_4k: v["can_request_4k"].as_bool().unwrap_or(false),
        max_quality_profile_id: v["max_quality_profile_id"].as_str().map(str::to_string),
    });
}

/// Fill one user's quota from `GET /users/{id}/quota`.
pub fn apply_user_quota(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    if !v.is_object() {
        return;
    }
    if v.get("error").is_some() {
        return;
    }
    state.user_quota = Some(UserQuotaRow {
        user: v["user"].as_str().unwrap_or_default().to_string(),
        limit_per_period: v["limit_per_period"].as_i64().unwrap_or(0),
        period_days: v["period_days"].as_i64().unwrap_or(0),
    });
}

/// Fill the global request auto-approval flags from `GET /settings/requests`.
pub fn apply_request_settings(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    if v.get("error").is_some() {
        return;
    }
    state.request_settings = RequestSettingsRow {
        auto_approve: v["auto_approve"].as_bool().unwrap_or(false),
        auto_approve_4k: v["auto_approve_4k"].as_bool().unwrap_or(false),
    };
}

/// Fill loaded plugins and targets from `GET /plugins`.
pub fn apply_plugins(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    state.plugins = v["plugins"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|p| PluginInfo {
                    name: p["name"].as_str().unwrap_or_default().to_string(),
                    loaded: p["loaded"].as_bool().unwrap_or(false),
                    error: p["error"].as_str().map(str::to_string),
                })
                .collect()
        })
        .unwrap_or_default();
    state.plugin_targets = v["targets"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|t| PluginTarget {
                    id: t["id"].as_i64().unwrap_or(0),
                    name: t["name"].as_str().unwrap_or_default().to_string(),
                    plugin: t["plugin"].as_str().map(str::to_string),
                })
                .collect()
        })
        .unwrap_or_default();
}

/// Fill one client's health from `GET /download-clients/{name}/health`.
pub fn apply_client_health(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    if !v.is_object() {
        return;
    }
    state.client_health = Some(ClientHealth {
        name: v["name"].as_str().unwrap_or_default().to_string(),
        reachable: v["reachable"].as_bool().unwrap_or(false),
        app_version: v["app_version"].as_str().map(str::to_string),
        webapi_version: v["webapi_version"].as_str().map(str::to_string),
        dl_speed: v["dl_speed"].as_u64().unwrap_or(0),
        up_speed: v["up_speed"].as_u64().unwrap_or(0),
        error: v["error"].as_str().map(str::to_string),
    });
}

/// Fill the torrent list from `GET /download-clients/{name}/torrents`.
pub fn apply_torrents(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    state.torrents = v["torrents"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|t| TorrentRow {
                    hash: t["hash"].as_str().unwrap_or_default().to_string(),
                    name: t["name"].as_str().unwrap_or_default().to_string(),
                    state: t["state"].as_str().unwrap_or_default().to_string(),
                    progress: t["progress"].as_f64().unwrap_or(0.0),
                    ratio: t["ratio"].as_f64().unwrap_or(0.0),
                    size: t["size"].as_u64().unwrap_or(0),
                    dlspeed: t["dlspeed"].as_u64().unwrap_or(0),
                    upspeed: t["upspeed"].as_u64().unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();
}

/// Fill the tracker aggregates from `GET /download-clients/{name}/tracker-stats`.
pub fn apply_tracker_stats(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    state.tracker_stats = v["trackers"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|t| TrackerStatRow {
                    host: t["host"].as_str().unwrap_or_default().to_string(),
                    torrents: t["torrents"].as_u64().unwrap_or(0),
                    size: t["size"].as_u64().unwrap_or(0),
                    average_ratio: t["average_ratio"].as_f64().unwrap_or(0.0),
                })
                .collect()
        })
        .unwrap_or_default();
}

/// Fill the RSS feeds from `GET /download-clients/{name}/rss/feeds`.
pub fn apply_rss_feeds(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.rss_feeds = items
        .iter()
        .map(|f| RssFeedRow {
            path: f["path"].as_str().unwrap_or_default().to_string(),
            url: f["url"].as_str().map(str::to_string),
            title: f["title"].as_str().map(str::to_string),
            last_build_date: f["last_build_date"].as_str().map(str::to_string),
            is_loading: f["is_loading"].as_bool().unwrap_or(false),
            has_error: f["has_error"].as_bool().unwrap_or(false),
        })
        .collect();
}

/// Fill the RSS rules from `GET /download-clients/{name}/rss/rules`.
pub fn apply_rss_rules(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.rss_rules = items
        .iter()
        .map(|r| RssRuleRow {
            name: r["name"].as_str().unwrap_or_default().to_string(),
            rule: serde_json::from_value(r["rule"].clone()).unwrap_or_default(),
        })
        .collect();
}

/// Fill the torrent rules from `GET /torrent-rules`.
pub fn apply_torrent_rules(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.torrent_rules = items
        .iter()
        .map(|r| {
            let c = &r["conditions"];
            TorrentRuleRow {
                id: r["id"].as_i64().unwrap_or(0),
                name: r["name"].as_str().unwrap_or_default().to_string(),
                conditions: TorrentRuleConditions {
                    older_than_days: c["older_than_days"].as_i64(),
                    completed_before_days: c["completed_before_days"].as_i64(),
                    seeding_time_hours: c["seeding_time_hours"].as_i64(),
                    ratio_at_least: c["ratio_at_least"].as_f64(),
                },
                action: r["action"].as_str().unwrap_or_default().to_string(),
                action_param: r["action_param"].as_str().map(str::to_string),
                enabled: r["enabled"].as_bool().unwrap_or(false),
                download_client: r["download_client"].as_str().map(str::to_string),
            }
        })
        .collect();
}

/// Report a rule dry run from `POST /torrent-rules/{id}/run`.
pub fn apply_rule_run(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let matched = v["matched"].as_i64().unwrap_or(0);
    let actions = v["actions"].as_array().map_or(0, |a| a.len());
    state.rule_run_summary = if matched == 0 {
        "no torrent matched".to_string()
    } else {
        format!("{matched} matched, {actions} actions")
    };
}

/// Fill the playback sessions from `GET /sessions`.
pub fn apply_sessions(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.sessions = items
        .iter()
        .map(|s| SessionRow {
            id: s["id"].as_str().unwrap_or_default().to_string(),
            user_id: s["user_id"].as_str().unwrap_or_default().to_string(),
            user_name: s["user_name"].as_str().unwrap_or_default().to_string(),
            item_id: s["item_id"].as_str().unwrap_or_default().to_string(),
            position_ticks: s["position_ticks"].as_i64().unwrap_or(0),
            is_paused: s["is_paused"].as_bool().unwrap_or(false),
        })
        .collect();
}

/// Fill the quality profiles from `GET /profiles`.
pub fn apply_profiles(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.profiles = items
        .iter()
        .filter_map(|p| {
            let id = p["id"].as_str().or(p["name"].as_str())?;
            Some(crate::ProfileInfo {
                id: id.to_string(),
                name: p["name"].as_str().unwrap_or(id).to_string(),
                builtin: p["builtin"].as_bool().unwrap_or(false),
                cutoff: p["cutoff"].as_str().map(str::to_string),
                qualities: strings(&p["qualities"]),
                required_audio: strings(&p["required_audio"]),
                tiers: p["language_tiers"]
                    .as_array()
                    .map(|tiers| {
                        tiers
                            .iter()
                            .map(|tier| crate::ProfileTier {
                                name: tier["name"].as_str().map(str::to_string),
                                score: tier["score"].as_i64().unwrap_or(0) as i32,
                                audio: strings(&tier["audio"]),
                                subs: strings(&tier["subs"]),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            })
        })
        .collect();
}

/// Remember the saved client's tokens from `POST /download-clients`.
pub fn apply_client_saved(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    if v.get("error").is_some() {
        return;
    }
    state.client_webhook_token = v["webhook_token"].as_str().unwrap_or_default().to_string();
    state.client_proxy_url = v["proxy_url"].as_str().unwrap_or_default().to_string();
    state.client_proxy_token = v["proxy_token"].as_str().unwrap_or_default().to_string();
}

/// Decide whether this page is a guest shell or the normal app.
pub fn apply_guest(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        state.guest_error = "unreachable".to_string();
        return;
    };
    if let Some(error) = v["error"].as_str() {
        state.guest_error = error.to_string();
        return;
    }
    if v["guest"].as_bool() != Some(true) {
        crate::client::subscribe_events(apply_event);
        crate::load_all();
        return;
    }
    let info = GuestInfo {
        label: v["label"].as_str().unwrap_or_default().to_string(),
        scope: v["scope"].as_str().unwrap_or("library").to_string(),
        item_id: v["item_id"].as_str().map(str::to_string),
        expires_at: v["expires_at"].as_str().unwrap_or_default().to_string(),
        session_id: v["session_id"].as_str().unwrap_or_default().to_string(),
    };
    if info.scope == "item"
        && let Some(item_id) = info.item_id.clone()
    {
        state.screen = Screen::ItemDetail;
        state.selected_item = Some(item_id);
    } else if !matches!(
        state.screen,
        Screen::Home | Screen::Library | Screen::ItemDetail | Screen::Seasons | Screen::Episode
    ) {
        state.screen = Screen::Home;
    }
    // OS/browser language first; the server preference fills in only when the
    // system named no supported language.
    if !crate::lang_from_url()
        && !crate::system_lang()
        && let Some(lang) = i18n::Lang::from_code(v["language"].as_str().unwrap_or_default())
    {
        state.lang = lang;
        state.subtitle_lang = lang.code().to_string();
    }
    state.guest = Some(info);
    crate::load_guest_data();
}

/// Fill the guest links list from `GET /guest-links`.
pub fn apply_guest_links(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    let Some(items) = value.as_array() else {
        return;
    };
    state.guest_links = items
        .iter()
        .map(|l| GuestLinkRow {
            id: l["id"].as_str().unwrap_or_default().to_string(),
            label: l["label"].as_str().unwrap_or_default().to_string(),
            scope: l["scope"].as_str().unwrap_or_default().to_string(),
            item_title: l["item_title"].as_str().unwrap_or_default().to_string(),
            expires_at: l["expires_at"].as_str().unwrap_or_default().to_string(),
            max_uses: l["max_uses"].as_i64(),
            max_per_ip: l["max_per_ip"].as_i64(),
            uses: l["uses"].as_i64().unwrap_or(0),
            active: l["active"].as_bool().unwrap_or(false),
            revoked: l["revoked_at"].is_string(),
            expired: l["expired"].as_bool().unwrap_or(false),
        })
        .collect();
}

/// Remember the link returned once by `POST /guest-links`.
pub fn apply_guest_created(state: &mut State, body: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    if let Some(error) = v["error"].as_str() {
        state.status = error.to_string();
        return;
    }
    let url = v["url"].as_str().unwrap_or_default();
    if !url.is_empty() {
        state.guest_created_url = crate::client::absolute_url(url);
        state.status = "Guest link created.".to_string();
    }
    state.guest_label = TextEdit::new("");
    crate::screens::settings::guests::load();
}
