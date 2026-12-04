use crate::{State, components};
use rune::{Cx, El, TextStyle, col, row, text};
use rune_kit::{Badge, BadgeVariant, Kit};

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let mut list = col().w_full().gap(8.0);
    if state.collections.is_empty() {
        list = list.child(components::empty_state(
            kit,
            "No collections yet",
            "Collections appear here once created.",
        ));
    } else {
        for (i, c) in state.collections.iter().enumerate() {
            list = list.child(
                row()
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .radius(kit.radius.sm)
                    .fill(kit.c.layer_03)
                    .border(1.0, kit.c.border_base)
                    .child(
                        text(format!("{}. {}", i + 1, c))
                            .font(kit.ty.body_medium)
                            .color(kit.c.text_base),
                    ),
            );
        }
    }
    col()
        .w_full()
        .gap(16.0)
        .child(
            text("Collections".to_string())
                .font(TextStyle::new(20.0, 600.0).lh(26.0))
                .color(kit.c.text_base),
        )
        .child(list)
        .child(
            Badge::new(state.collections.len().to_string())
                .variant(BadgeVariant::Accent)
                .build(kit),
        )
}
