use crate::{LibraryItem, State, components};
use rune::{Cx, El, TextStyle, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Kit};

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let mut list = col().w_full().gap(8.0);
    if state.wanted.is_empty() {
        list = list.child(components::empty_state(
            kit,
            "Nothing wanted",
            "Monitored items whose files are missing appear here.",
        ));
    } else {
        for item in &state.wanted {
            list = list.child(wanted_row(item, kit));
        }
    }
    col()
        .w_full()
        .gap(16.0)
        .child(
            text("Wanted / missing".to_string())
                .font(TextStyle::new(20.0, 600.0).lh(26.0))
                .color(kit.c.text_base),
        )
        .child(list)
}

fn wanted_row(item: &LibraryItem, kit: &Kit) -> El {
    row()
        .w_full()
        .gap(12.0)
        .px(12.0)
        .py(10.0)
        .radius(kit.radius.sm)
        .fill(kit.c.layer_03)
        .border(1.0, kit.c.border_base)
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(
                    text(item.title.clone())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    text(format!("{} · {}", item.kind, item.year_label()))
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                ),
        )
        .child(
            Badge::new(item.monitor_mode.clone())
                .variant(BadgeVariant::Accent)
                .build(kit),
        )
}
