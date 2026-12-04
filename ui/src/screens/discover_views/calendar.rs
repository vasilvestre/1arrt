use crate::{LibraryItem, State, components};
use rune::{Cx, El, TextStyle, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

fn day_chip(kit: &Kit, day: &str, date: &str, today: bool) -> El {
    let (fill, ink, day_ink) = if today {
        (kit.c.bg_accent, kit.c.text_contrast, kit.c.text_contrast)
    } else {
        (kit.c.layer_02, kit.c.text_base, kit.c.text_muted)
    };

    col()
        .w(52.0)
        .gap(2.0)
        .items_center()
        .padding(8.0)
        .radius(kit.radius.sm)
        .fill(fill)
        .child(text(day.to_string()).font(kit.ty.small).color(day_ink))
        .child(text(date.to_string()).font(kit.ty.ui_medium).color(ink))
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = (state, cx);

    let weekdays = [
        ("Mon", "1"),
        ("Tue", "2"),
        ("Wed", "3"),
        ("Thu", "4"),
        ("Fri", "5"),
        ("Sat", "6"),
        ("Sun", "7"),
    ];

    let mut week_strip = row().gap(8.0);
    for (day, date) in weekdays {
        week_strip = week_strip.child(day_chip(kit, day, date, date == "3"));
    }

    let previous = Button::new("Previous")
        .variant(ButtonVariant::Ghost)
        .on_press(|_: &mut State| {})
        .build(kit);
    let next = Button::new("Next")
        .variant(ButtonVariant::Ghost)
        .on_press(|_: &mut State| {})
        .build(kit);

    let header = col()
        .w_full()
        .gap(16.0)
        .padding(16.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(
            row()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    col()
                        .gap(2.0)
                        .child(
                            text("This week")
                                .font(kit.ty.ui_medium)
                                .color(kit.c.text_base),
                        )
                        .child(
                            text("December 1 - December 7, 2026")
                                .font(kit.ty.small)
                                .color(kit.c.text_muted),
                        ),
                )
                .child(row().gap(8.0).child(previous).child(next)),
        )
        .child(week_strip);

    let mut list = col().w_full().gap(8.0);
    if state.calendar_items.is_empty() {
        list = list.child(components::empty_state(
            kit,
            "No calendar entries",
            "Items appear here as they are scanned or updated.",
        ));
    } else {
        for item in &state.calendar_items {
            list = list.child(calendar_row(item, kit));
        }
    }

    col().gap(16.0).child(header).child(list)
}

fn calendar_row(item: &LibraryItem, kit: &Kit) -> El {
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
}
