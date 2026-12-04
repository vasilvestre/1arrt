use crate::{LibraryItem, State, components};
use rune::{Cx, El, TextStyle, col, el, row, text};
use rune_kit::{Badge, BadgeVariant, Kit};

const CARD_W: f32 = 180.0;
const CARD_H: f32 = 110.0;

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

    let series: Vec<&LibraryItem> = state
        .library
        .iter()
        .filter(|item| {
            item.kind.eq_ignore_ascii_case("series") || item.kind.eq_ignore_ascii_case("anime")
        })
        .collect();

    let mut body = col().w_full().gap(16.0);

    if series.is_empty() {
        return body.child(components::empty_state(
            kit,
            "No series",
            "Scan a TV or anime folder to populate seasons.",
        ));
    }

    let cards = series.iter().map(|item| season_card(kit, item));
    body = body.child(
        row()
            .w_full()
            .max_w(896.0)
            .flex_wrap()
            .gap(16.0)
            .children(cards),
    );
    body
}

fn season_card(kit: &Kit, item: &LibraryItem) -> El {
    let initial = item
        .title
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    col()
        .w(CARD_W)
        .gap(8.0)
        .child(
            el().w(CARD_W)
                .h(CARD_H)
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
        .child(
            Badge::new("Episodes unknown")
                .variant(BadgeVariant::Subtle)
                .build(kit),
        )
}
