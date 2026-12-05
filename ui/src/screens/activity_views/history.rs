use crate::{State, components};
use rune::{Cx, El, TextStyle, col, row, text};
use rune_kit::{Badge, BadgeVariant, Kit};

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let mut list = col().w_full().gap(8.0);
    if state.history.is_empty() {
        list = list.child(components::empty_state(
            kit,
            "No import history",
            "Imports and failures appear here.",
        ));
    } else {
        for entry in &state.history {
            let variant = if entry.status == "failed" {
                BadgeVariant::Neutral
            } else {
                BadgeVariant::Accent
            };
            list = list.child(
                row()
                    .w_full()
                    .gap(12.0)
                    .center_y()
                    .px(12.0)
                    .py(8.0)
                    .radius(kit.radius.sm)
                    .fill(kit.c.layer_03)
                    .border(1.0, kit.c.border_base)
                    .child(
                        col()
                            .grow(1.0)
                            .gap(2.0)
                            .child(
                                text(entry.source.clone())
                                    .font(kit.ty.body_medium)
                                    .color(kit.c.text_base)
                                    .truncate(),
                            )
                            .child(
                                text(
                                    entry
                                        .reason
                                        .clone()
                                        .unwrap_or_else(|| entry.created_at.clone()),
                                )
                                .font(kit.ty.small)
                                .color(kit.c.text_muted)
                                .truncate(),
                            ),
                    )
                    .child(Badge::new(entry.status.clone()).variant(variant).build(kit)),
            );
        }
    }
    col()
        .w_full()
        .gap(16.0)
        .child(
            text("History".to_string())
                .font(TextStyle::new(20.0, 600.0).lh(26.0))
                .color(kit.c.text_base),
        )
        .child(list)
        .child(
            Badge::new(state.history.len().to_string())
                .variant(BadgeVariant::Subtle)
                .build(kit),
        )
}
