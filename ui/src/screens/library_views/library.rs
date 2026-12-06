use crate::catalog::{self, Entry};
use crate::screens::home::entry_card;
use crate::{State, components};
use rune::{Cx, El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

const FILTERS: [&str; 5] = ["All", "Movies", "Series", "Anime", "Music"];
const MODES: [&str; 5] = ["all", "future", "first", "latest", "none"];

/// Add or remove an item from the bulk selection. Selecting a series card selects
/// every episode of it.
pub fn toggle_selection(state: &mut State, id: &str) {
    let ids: Vec<String> = match catalog::series_of(&state.library, id) {
        Some(series) => series.episodes.iter().map(|e| e.id.clone()).collect(),
        None => vec![id.to_string()],
    };
    if state.selected_items.iter().any(|selected| selected == id) {
        state
            .selected_items
            .retain(|selected| !ids.contains(selected));
    } else {
        state.selected_items.extend(ids);
    }
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

    let search = TextInput::new(&state.library_query)
        .on_edit(|s: &mut State| &mut s.library_query)
        .placeholder("Search the library")
        .label("Search the library")
        .width(Some(280.0))
        .build(kit);
    let chips = FILTERS.iter().map(|label| {
        let filter = label.to_string();
        Button::new(*label)
            .variant(if state.library_filter == *label {
                ButtonVariant::Contrast
            } else {
                ButtonVariant::Ghost
            })
            .on_press(move |s: &mut State| s.library_filter = filter.clone())
            .build(kit)
    });
    let mut toolbar = row()
        .w_full()
        .flex_wrap()
        .gap(8.0)
        .items_center()
        .child(search)
        .children(chips);
    // Monitor modes belong to the *arr pipeline; a media-only build has nothing to bulk edit.
    if state.caps.arr {
        toolbar = toolbar.child(
            Button::new(if state.library_selecting {
                "Done"
            } else {
                "Select"
            })
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut State| {
                s.library_selecting = !s.library_selecting;
                s.selected_items.clear();
            })
            .build(kit),
        );
    }

    let query = state.library_query.text.clone();
    let entries: Vec<Entry> = catalog::entries(&state.library)
        .into_iter()
        .filter(|entry| {
            catalog::matches_kind(entry, &state.library_filter)
                && catalog::matches_query(entry, &query)
        })
        .collect();

    let mut body = col().w_full().gap(24.0).child(toolbar);
    if !state.selected_items.is_empty() {
        body = body.child(bulk_bar(state, kit));
    }

    if entries.is_empty() {
        let (title, message) = if state.library.is_empty() {
            (
                "No media yet",
                "Add a library folder in Settings, then run a scan from Tasks.",
            )
        } else {
            ("Nothing found", "No title matches this search and filter.")
        };
        return body.child(components::empty_state(kit, title, message));
    }
    let cards = entries.iter().map(|entry| {
        let first = match entry {
            Entry::Item(item) => &item.id,
            Entry::Series(series) => &series.episodes[0].id,
        };
        entry_card(kit, entry, state.selected_items.contains(first))
    });
    body.child(row().w_full().flex_wrap().gap(16.0).children(cards))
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
