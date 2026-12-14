use crate::catalog::{self, Entry};
use crate::screens::titles::{self, entry_card};
use crate::theme::tokens;
use crate::{MetadataRow, State, components, i18n};
use rune::{Cx, El, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};
use std::time::Duration;

const FILTERS: [&str; 5] = ["All", "Movies", "Series", "Anime", "Music"];
const MODES: [&str; 5] = ["all", "future", "first", "latest", "none"];

/// Empty the library search box.
fn clear_query(state: &mut State) {
    state.library_query.text.clear();
    state.library_query.anchor = 0;
    state.library_query.focus = 0;
    state.remote_dirty = true;
}

/// The grid shape, drawn before the posters land, so the page keeps its proportions.
fn loading_grid(kit: &Kit) -> El {
    let mut grid = row().w_full().flex_wrap().gap(16.0);
    for i in 0..18 {
        grid = grid.child(
            col()
                .w(components::CARD_W)
                .gap(8.0)
                .key(format!("loading-{i}"))
                .child(components::skeleton(
                    kit,
                    components::CARD_W,
                    components::CARD_W * 1.5,
                ))
                .child(components::skeleton(kit, components::CARD_W * 0.8, 12.0)),
        );
    }
    grid
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

    let query = state.library_query.text.clone();
    let entries: Vec<Entry> = catalog::entries(&state.library)
        .into_iter()
        .filter(|entry| {
            catalog::matches_kind(entry, &state.library_filter)
                && catalog::matches_query(entry, &query)
        })
        .collect();

    let placeholder = i18n::t(state.lang, "Search the library");
    let search = TextInput::new(&state.library_query)
        .on_edit(|s: &mut State| &mut s.library_query)
        .on_change(|s: &mut State, tx: &mut Tx| {
            s.remote_dirty = true;
            tx.wake_after(Duration::ZERO);
        })
        .placeholder(placeholder.clone())
        .label(placeholder)
        .width(Some(280.0))
        .build(kit);
    // The filter value stays English, so a language switch never hides the library.
    let chips = FILTERS.iter().map(|label| {
        let filter = label.to_string();
        Button::new(i18n::t(state.lang, label))
            .variant(if state.library_filter == *label {
                ButtonVariant::Contrast
            } else {
                ButtonVariant::Ghost
            })
            .on_press(move |s: &mut State| s.library_filter = filter.clone())
            .build(kit)
    });
    let mut toolbar = row().w_full().flex_wrap().gap(8.0).items_center();
    // In the streaming layout the top bar holds the search and the kinds.
    if !titles::streaming(state) {
        toolbar = toolbar.child(search).children(chips);
    }
    if !query.trim().is_empty() {
        toolbar = toolbar.child(
            Button::new(i18n::t(state.lang, "Clear"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| clear_query(s))
                .build(kit),
        );
    }
    // Monitor modes belong to the *arr pipeline; a media-only build has nothing to bulk edit,
    // and the streaming layout is for watching: bulk edits stay in Manage.
    if state.caps.arr && !titles::streaming(state) && state.guest.is_none() {
        toolbar = toolbar.child(
            Button::new(i18n::t(
                state.lang,
                if state.library_selecting {
                    "Done"
                } else {
                    "Select"
                },
            ))
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut State| {
                s.library_selecting = !s.library_selecting;
                s.selected_items.clear();
            })
            .build(kit),
        );
    }

    if titles::browsing(state) {
        return browse(state, kit, &entries);
    }
    let mut body = col().w_full().gap(24.0).child(toolbar);
    // Nothing is known yet on the first paint, so a count of zero would be a lie.
    if state.library_loaded {
        let count = i18n::t(
            state.lang,
            if entries.len() == 1 {
                "{n} title"
            } else {
                "{n} titles"
            },
        )
        .replace("{n}", &entries.len().to_string());
        body = body.child(text(count).font(kit.ty.small).color(kit.c.text_muted));
    }
    if !state.selected_items.is_empty() {
        body = body.child(bulk_bar(state, kit));
    }

    let remote = remote_section(state, kit, &entries);
    if entries.is_empty() {
        if let Some(remote) = remote {
            return body.child(remote);
        }
        if !state.library_loaded {
            return body.child(loading_grid(kit));
        }
        let (title, message) = if state.library.is_empty() {
            (
                i18n::t(state.lang, "No media yet"),
                i18n::t(
                    state.lang,
                    "Add a library folder in Settings, then run a scan from Tasks.",
                ),
            )
        } else {
            (
                i18n::t(state.lang, "Nothing found"),
                i18n::t(state.lang, "No title matches this search and filter."),
            )
        };
        return body.child(components::empty_state(kit, &title, &message));
    }
    let cards = entries.iter().map(|entry| {
        let first = match entry {
            Entry::Item(item) => &item.id,
            Entry::Series(series) => &series.episodes[0].id,
        };
        entry_card(state, kit, entry, state.selected_items.contains(first))
    });
    body = body.child(row().w_full().flex_wrap().gap(16.0).children(cards));
    match remote {
        Some(remote) => body.child(remote),
        None => body,
    }
}

/// The streaming Library: the kind's rotating hero over its ambient wash (the kind and the
/// search are picked in the top bar), then one row of wide tiles per decade, newest first, so
/// every title has a place.
fn browse(state: &State, kit: &Kit, entries: &[Entry]) -> El {
    let gutter = tokens::PAGE_GUTTER;
    let page = col().w_full().gap(24.0);
    let page = match titles::showcase(state, kit) {
        Some((ambient, hero)) => page.child(ambient).child(hero),
        None => page,
    };
    if entries.is_empty() {
        return page.child(col().w_full().px(gutter).child(components::empty_state(
            kit,
            i18n::t(state.lang, "Nothing found"),
            i18n::t(state.lang, "No title matches this search and filter."),
        )));
    }
    let mut decades: Vec<(Option<i32>, Vec<&Entry>)> = Vec::new();
    for entry in entries {
        let decade = entry.first().year.filter(|y| *y > 0).map(|y| y / 10 * 10);
        match decades.iter_mut().find(|(d, _)| *d == decade) {
            Some((_, row)) => row.push(entry),
            None => decades.push((decade, vec![entry])),
        }
    }
    // Newest decade first; titles without a year last.
    decades.sort_by_key(|(decade, _)| std::cmp::Reverse(decade.unwrap_or(i32::MIN)));
    let count = decades.len();
    let stagger = rune::Stagger::new(0.06);
    let rows = decades.into_iter().enumerate().map(|(i, (decade, row))| {
        let title = match decade {
            Some(decade) => i18n::t(state.lang, "The {n}s").replace("{n}", &decade.to_string()),
            None => i18n::t(state.lang, "Other"),
        };
        let cards = row
            .into_iter()
            .map(|entry| titles::entry_tile(state, kit, &title, entry, false, true))
            .collect();
        components::shelf::<State>(kit, &title, gutter, cards)
            .transition(rune::Transition::offset(0.0, 18.0).combined(rune::Transition::opacity()))
            .enter_delay(stagger.delay(i, count))
    });
    // Room under the last row, which a full-bleed page has no padding to give.
    page.children(rows).child(el().h(tokens::SPACE_4 * 2.0))
}

/// How long typing must pause before the Library search also asks TMDB.
const REMOTE_DELAY: f64 = 0.4;

/// Run the TMDB search once typing in the Library search has paused. Called from `poll`.
pub fn poll_remote_search(state: &mut State, clock: f64, tx: &mut Tx) -> bool {
    if std::mem::take(&mut state.remote_dirty) {
        state.remote_due = Some(clock + REMOTE_DELAY);
    }
    let Some(due) = state.remote_due else {
        return false;
    };
    if clock < due {
        tx.wake_after(Duration::from_secs_f64(due - clock));
        return false;
    }
    state.remote_due = None;
    remote_search(state);
    true
}

/// Search TMDB movies and series for the Library query. Answers to an older query are
/// dropped.
fn remote_search(state: &mut State) {
    let query = state.library_query.text.trim().to_string();
    if query == state.remote_query {
        return;
    }
    state.remote_results.clear();
    state.remote_query = query.clone();
    if query.chars().count() < 2 || !state.caps.tmdb {
        return;
    }
    for kind in ["movie", "series"] {
        let asked = query.clone();
        crate::client::spawn_get(
            &format!("metadata/{kind}/search?q={}", urlencode(&query)),
            move |s, body| {
                if s.remote_query != asked {
                    return;
                }
                let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) else {
                    return;
                };
                let Some(items) = value.as_array() else {
                    return;
                };
                s.remote_results.extend(crate::responses::parse_metadata(
                    &items[..items.len().min(12)],
                    kind,
                ));
            },
        );
    }
}

/// TMDB titles matching the search that the library does not have, Seerr style: poster,
/// year, and a Request button that asks the download pipeline for it.
fn remote_section(state: &State, kit: &Kit, found: &[Entry]) -> Option<El> {
    if state.guest.is_some()
        || !state.caps.tmdb
        || !matches!(state.library_filter.as_str(), "All" | "Movies" | "Series")
    {
        return None;
    }
    let owned = |row: &MetadataRow| {
        found
            .iter()
            .any(|entry| entry.title().eq_ignore_ascii_case(&row.title))
    };
    let cards: Vec<El> = state
        .remote_results
        .iter()
        .filter(|row| match state.library_filter.as_str() {
            "Movies" => row.kind == "movie",
            "Series" => row.kind == "series",
            _ => true,
        })
        .filter(|row| !owned(row))
        .map(|row| remote_card(state, kit, row))
        .collect();
    if cards.is_empty() {
        return None;
    }
    Some(
        col()
            .w_full()
            .gap(12.0)
            .child(components::section_title(kit, "Not in your library"))
            .child(row().w_full().flex_wrap().gap(16.0).children(cards)),
    )
}

fn remote_card(state: &State, kit: &Kit, item: &MetadataRow) -> El {
    let caption = match item.year {
        Some(year) => format!("{year} · {}", kind_label(&item.kind)),
        None => kind_label(&item.kind).to_string(),
    };
    let status = state
        .requests
        .iter()
        .find(|r| r.title.eq_ignore_ascii_case(&item.title) && r.year == item.year)
        .map(|r| r.status.clone());
    let card = components::media_card(
        kit,
        &item.title,
        caption,
        false,
        item.poster_url.as_deref(),
        |_: &mut State| {},
    );
    // Requests go through the *arr pipeline; a media-only build only shows what exists.
    if !state.caps.arr {
        return card;
    }
    let action = match status {
        Some(status) => text(request_label(&status))
            .font(kit.ty.small)
            .color(kit.c.text_muted),
        None => {
            let mut body = serde_json::json!({
                "title": item.title,
                "year": item.year,
                "kind": item.kind,
            });
            if !state.request_profile.is_empty() {
                body["quality_profile_id"] =
                    serde_json::Value::String(state.request_profile.clone());
            }
            let body = body.to_string();
            Button::new("Request")
                .variant(ButtonVariant::Submit)
                .on_press(move |_: &mut State| request(body.clone()))
                .build(kit)
        }
    };
    col()
        .w(components::CARD_W)
        .gap(8.0)
        .child(card)
        .child(action)
}

/// Create a request and approve it straight away: the person searching is the one who
/// decides here, so the pipeline starts looking for a release at once.
pub(crate) fn request(body: String) {
    crate::client::spawn_post_json("requests", body, |s, resp| {
        let id = serde_json::from_str::<serde_json::Value>(&resp)
            .ok()
            .and_then(|value| value["id"].as_i64());
        let Some(id) = id else {
            s.status = format!("request failed: {resp}");
            return;
        };
        crate::client::spawn_get("requests", |s, body| {
            crate::responses::apply_requests(s, &body)
        });
        crate::client::spawn_post_json(
            &format!("requests/{id}/approve"),
            "{}".to_string(),
            |_, _| {
                crate::client::spawn_get("requests", |s, body| {
                    crate::responses::apply_requests(s, &body)
                });
            },
        );
    });
}

fn kind_label(kind: &str) -> &'static str {
    if kind == "series" { "Series" } else { "Movie" }
}

fn request_label(status: &str) -> String {
    match status {
        "pending" => "Requested".to_string(),
        "approved" => "Searching for a release".to_string(),
        "available" => "Downloading".to_string(),
        other => other.to_string(),
    }
}

fn urlencode(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_string()
            } else {
                let mut buf = [0u8; 4];
                c.encode_utf8(&mut buf)
                    .bytes()
                    .map(|b| format!("%{b:02X}"))
                    .collect()
            }
        })
        .collect()
}

/// Monitor mode buttons for the selected items.
fn bulk_bar(state: &State, kit: &Kit) -> El {
    let mut modes = row().gap(8.0);
    for mode in MODES {
        let mode = mode.to_string();
        modes = modes.child(
            Button::new(format!("Set {mode}"))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| {
                    let body = serde_json::json!({"ids": s.selected_items, "monitor_mode": mode})
                        .to_string();
                    let mode = mode.clone();
                    crate::client::spawn_post_json("items/bulk", body, move |s, resp| {
                        if resp.contains("\"ok\"") {
                            for item in s.library.iter_mut() {
                                if s.selected_items.contains(&item.id) {
                                    item.monitor_mode = mode.clone();
                                }
                            }
                            s.selected_items.clear();
                            s.status = format!("bulk update: {resp}");
                        } else {
                            s.status = format!("bulk failed: {resp}");
                        }
                    });
                })
                .build(kit),
        );
    }
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text(format!("{} selected", state.selected_items.len()))
                .font(kit.ty.body_medium)
                .color(kit.c.text_base),
        )
        .child(modes)
        .child(
            Button::new("Clear selection")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| s.selected_items.clear())
                .build(kit),
        )
}
