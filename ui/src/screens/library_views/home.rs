use crate::{LibraryItem, State, components};
use rune::{Cx, El, TextStyle, col, el, row, text};
use rune_kit::Kit;

const GRID_POSTER_W: f32 = 128.0;
const GRID_POSTER_H: f32 = 184.0;

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

    let mut body = col().w_full().gap(24.0);

    body = body.child(section_title(kit, "Recently added"));
    if state.latest.is_empty() {
        body = body.child(components::empty_state(
            kit,
            "Nothing added yet",
            "Run a scan to populate recently added items.",
        ));
    } else {
        let cards = state
            .latest
            .iter()
            .take(12)
            .map(|item| poster_card(kit, item, GRID_POSTER_W, GRID_POSTER_H));
        body = body.child(
            row()
                .w_full()
                .max_w(896.0)
                .flex_wrap()
                .gap(16.0)
                .children(cards),
        );
    }

    body = body.child(section_title(kit, "Library"));
    if state.library.is_empty() {
        body = body.child(components::empty_state(
            kit,
            "No media yet",
            "Scan a library folder to populate the grid.",
        ));
    } else {
        let cards = state
            .library
            .iter()
            .take(12)
            .map(|item| poster_card(kit, item, GRID_POSTER_W, GRID_POSTER_H));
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

fn section_title(kit: &Kit, title: &str) -> El {
    text(title.to_string())
        .font(TextStyle::new(16.0, 600.0).lh(22.0))
        .color(kit.c.text_base)
}

fn poster_card(kit: &Kit, item: &LibraryItem, width: f32, height: f32) -> El {
    let initial = item
        .title
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let id = item.id.clone();
    col()
        .w(width)
        .gap(8.0)
        .on_press(move |s: &mut State| {
            s.selected_item = Some(id.clone());
            s.screen = crate::Screen::ItemDetail;
        })
        .child(
            el().w(width)
                .h(height)
                .radius(8.0)
                .fill(kit.c.layer_03)
                .border(1.0, kit.c.border_muted)
                .items_center()
                .justify_center()
                .child(
                    text(initial)
                        .font(TextStyle::new(40.0, 700.0))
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
                .color(kit.c.text_muted)
                .truncate(),
        )
}
