use crate::{LibraryItem, State, components};
use rune::{Cx, El, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

const POSTER_W: f32 = 128.0;
const POSTER_H: f32 = 184.0;

const FILTERS: [&str; 5] = ["All", "Movies", "Series", "Anime", "Music"];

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
        let cards = filtered.iter().map(|item| poster_card(kit, item));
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

fn poster_card(kit: &Kit, item: &LibraryItem) -> El {
    let initial = item
        .title
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    col()
        .w(POSTER_W)
        .gap(8.0)
        .child(
            el().w(POSTER_W)
                .h(POSTER_H)
                .radius(8.0)
                .fill(kit.c.layer_03)
                .border(1.0, kit.c.border_muted)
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
