use crate::{LibraryItem, State, components};
use rune::{Cx, El, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

const POSTER_W: f32 = 128.0;
const POSTER_H: f32 = 184.0;

const FILTERS: [&str; 5] = ["All", "Movies", "Series", "Anime", "Music"];
const MODES: [&str; 5] = ["all", "future", "first", "latest", "none"];

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

    let chips = FILTERS.iter().map(|label| {
        let filter = label.to_string();
        let active = state.library_filter == *label;
        let variant = if active {
            ButtonVariant::Contrast
        } else {
            ButtonVariant::Ghost
        };
        Button::new(*label)
            .variant(variant)
            .on_press(move |s: &mut State| s.library_filter = filter.clone())
            .build(kit)
    });

    let filtered: Vec<&LibraryItem> = state
        .library
        .iter()
        .filter(|item| matches_filter(item, &state.library_filter))
        .collect();

    let mut body = col()
        .w_full()
        .gap(24.0)
        .child(row().gap(8.0).children(chips));

    if !state.selected_items.is_empty() {
        let count = state.selected_items.len();
        let mut mode_buttons = row().gap(8.0);
        for mode in MODES {
            let mode = mode.to_string();
            let btn = Button::new(format!("Set {}", mode))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| {
                    let ids = s.selected_items.clone();
                    let body = serde_json::json!({"ids": ids, "monitor_mode": mode}).to_string();
                    let mode_clone = mode.clone();
                    crate::client::spawn_post_json("items/bulk", body, move |s, resp| {
                        if resp.contains("\"ok\"") {
                            for item in s.library.iter_mut() {
                                if s.selected_items.contains(&item.id) {
                                    item.monitor_mode = mode_clone.clone();
                                }
                            }
                            s.selected_items.clear();
                            s.status = format!("bulk update: {}", resp);
                        } else {
                            s.status = format!("bulk failed: {}", resp);
                        }
                    });
                })
                .build(kit);
            mode_buttons = mode_buttons.child(btn);
        }
        let clear = Button::new("Clear selection")
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| s.selected_items.clear())
            .build(kit);
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(format!("{} selected", count))
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base),
                )
                .child(mode_buttons)
                .child(clear),
        );
    }

    if filtered.is_empty() {
        let (title, message) = if state.library.is_empty() {
            (
                "No media yet",
                "Scan a library folder to populate the grid.",
            )
        } else {
            ("No items", "No items match this filter.")
        };
        body = body.child(components::empty_state(kit, title, message));
    } else {
        let cards = filtered.iter().map(|item| {
            let selected = state.selected_items.contains(&item.id);
            poster_card(kit, item, selected)
        });
        body = body.child(
            row()
                .w_full()
                .max_w(896.0)
                .flex_wrap()
                .gap(16.0)
                .children(cards),
        );
    }

    body
}

fn matches_filter(item: &LibraryItem, filter: &str) -> bool {
    match filter {
        "Movies" => item.kind.eq_ignore_ascii_case("movie"),
        "Series" => item.kind.eq_ignore_ascii_case("series"),
        "Anime" => item.kind.eq_ignore_ascii_case("anime"),
        "Music" => item.kind.eq_ignore_ascii_case("music"),
        _ => true,
    }
}

fn poster_card(kit: &Kit, item: &LibraryItem, selected: bool) -> El {
    let initial = item
        .title
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let id = item.id.clone();
    let border = if selected {
        kit.c.bg_accent
    } else {
        kit.c.border_muted
    };
    col()
        .w(POSTER_W)
        .gap(8.0)
        .on_press(move |s: &mut State| {
            s.selected_item = Some(id.clone());
            if s.selected_items.contains(&id) {
                s.selected_items.retain(|x| x != &id);
            } else {
                s.selected_items.push(id.clone());
            }
        })
        .child(
            el().w(POSTER_W)
                .h(POSTER_H)
                .radius(8.0)
                .fill(kit.c.layer_03)
                .border(2.0, border)
                .items_center()
                .justify_center()
                .child(
                    text(initial)
                        .font(TextStyle::new(36.0, 700.0))
                        .color(kit.c.text_faint),
                ),
        )
        .child(
            text(item.title.clone())
                .font(kit.ty.text_small_medium)
                .color(kit.c.text_base)
                .truncate(),
        )
        .child(
            text(format!("{} / {}", item.kind, item.year_label()))
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_muted),
        )
}
