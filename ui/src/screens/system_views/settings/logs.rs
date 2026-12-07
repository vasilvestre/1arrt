//! Recent server log lines, redacted before they reach this screen.

use super::{ChipAction, chips, group};
use crate::{State, components};
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

/// Levels offered as filters; empty means every level.
const LEVELS: [&str; 5] = ["", "INFO", "WARN", "ERROR", "DEBUG"];

/// `/api/v1/debug/logs`: the buffered lines, filtered by `level` when set.
pub fn load(level: &str) {
    let path = if level.is_empty() {
        "debug/logs".to_string()
    } else {
        format!("debug/logs?level={level}")
    };
    crate::client::spawn_get(&path, |s, body| crate::responses::apply_logs(s, &body));
}

fn level_color(kit: &Kit, level: &str) -> rune::Color {
    match level.to_ascii_uppercase().as_str() {
        "ERROR" => kit.c.danger.fg,
        "WARN" => kit.c.warning.fg,
        "INFO" => kit.c.info.fg,
        _ => kit.c.text_muted,
    }
}

fn line_row(kit: &Kit, line: &crate::LogRow) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_start()
        .px(12.0)
        .py(6.0)
        .radius(kit.radius.sm)
        .fill(kit.c.layer_03)
        .border(1.0, kit.c.border_base)
        .child(
            text(line.timestamp.clone())
                .w(180.0)
                .font(kit.ty.mono)
                .color(kit.c.text_muted)
                .truncate(),
        )
        .child(
            text(line.level.clone())
                .w(56.0)
                .font(kit.ty.mono)
                .color(level_color(kit, &line.level)),
        )
        .child(
            text(line.target.clone())
                .w(160.0)
                .font(kit.ty.mono)
                .color(kit.c.text_muted)
                .truncate(),
        )
        .child(
            text(line.message.clone())
                .grow(1.0)
                .min_w(0.0)
                .font(kit.ty.mono)
                .color(kit.c.text_base)
                .wrap(),
        )
}

pub fn view(state: &State, kit: &Kit) -> El {
    let filter = chips(
        kit,
        "Level",
        LEVELS.into_iter().map(|level| {
            let active = state.logs_level.eq_ignore_ascii_case(level);
            let title = if level.is_empty() {
                "All".to_string()
            } else {
                level.to_string()
            };
            let action: ChipAction = Box::new(move |s: &mut State| {
                s.logs_level = level.to_string();
                load(&s.logs_level);
            });
            (title, active, action)
        }),
    );
    let refresh = Button::new("Refresh")
        .variant(ButtonVariant::Outline)
        .on_press(|s: &mut State| {
            let level = s.logs_level.clone();
            load(&level);
        })
        .build(kit);

    let mut list = col().w_full().gap(4.0);
    if state.logs.is_empty() {
        list = list.child(components::empty_state(
            kit,
            "No log lines",
            "Lines appear here as the server logs them. Secrets are redacted.",
        ));
    } else {
        for line in &state.logs {
            list = list.child(line_row(kit, line));
        }
    }

    group(
        kit,
        "Recent logs",
        "The last lines the server wrote. Secrets are redacted before they reach this screen.",
    )
    .child(
        row()
            .w_full()
            .gap(8.0)
            .items_end()
            .child(filter.grow(1.0))
            .child(refresh),
    )
    .child(list)
}
