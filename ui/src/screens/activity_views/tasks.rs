use crate::{State, TaskRow, components};
use rune::{Color, Cx, El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Divider, Kit, TextInput};

fn pill(kit: &Kit, label: &str, fill: Color, ink: Color) -> El {
    row()
        .h(18.0)
        .px(6.0)
        .gap(4.0)
        .center()
        .radius(9.0)
        .fill(fill)
        .child(text(label.to_string()).font(kit.ty.small_medium).color(ink))
}

fn status_badge(kit: &Kit, status: &str) -> El {
    match status.to_ascii_lowercase().as_str() {
        "running" => pill(kit, status, kit.c.info.bg, kit.c.info.fg),
        "failed" | "error" => pill(kit, status, kit.c.danger.bg, kit.c.danger.fg),
        "queued" | "pending" => pill(kit, status, kit.c.warning.bg, kit.c.warning.fg),
        "done" | "completed" | "success" => pill(kit, status, kit.c.success.bg, kit.c.success.fg),
        _ => pill(kit, status, kit.c.layer_02, kit.c.text_muted),
    }
}

fn header_row(kit: &Kit) -> El {
    row()
        .w_full()
        .gap(16.0)
        .items_center()
        .px(16.0)
        .py(8.0)
        .fill(kit.c.layer_02)
        .child(
            text("Task")
                .grow(1.0)
                .font(kit.ty.small_medium)
                .color(kit.c.text_muted),
        )
        .child(
            text("Started")
                .w(200.0)
                .font(kit.ty.small_medium)
                .color(kit.c.text_muted),
        )
        .child(
            text("Files seen / changed")
                .w(160.0)
                .font(kit.ty.small_medium)
                .color(kit.c.text_muted),
        )
        .child(
            text("Status")
                .w(110.0)
                .font(kit.ty.small_medium)
                .color(kit.c.text_muted),
        )
}

fn table_row(kit: &Kit, task: &TaskRow) -> El {
    row()
        .w_full()
        .gap(16.0)
        .items_center()
        .px(16.0)
        .py(8.0)
        .hover_fill(kit.c.layer_02)
        .child(
            text(format!("Scan #{}", task.id))
                .grow(1.0)
                .font(kit.ty.ui_medium)
                .color(kit.c.text_base),
        )
        .child(
            text(task.started_at.clone())
                .w(200.0)
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        )
        .child(
            text(format!("{} / {}", task.files_seen, task.files_changed))
                .w(160.0)
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        )
        .child(row().w(110.0).child(status_badge(kit, &task.status)))
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

    let mut body = col().gap(16.0).child(
        row()
            .w_full()
            .justify_between()
            .items_center()
            .child(
                text("Scheduled tasks")
                    .font(kit.ty.ui_medium)
                    .color(kit.c.text_base),
            )
            .child(
                Badge::new(format!("{} tasks", state.tasks.len()))
                    .variant(BadgeVariant::Subtle)
                    .build(kit),
            ),
    );

    let name_field = TextInput::new(&state.sched_name)
        .on_edit(|s: &mut State| &mut s.sched_name)
        .label("Task name")
        .placeholder("Nightly scan")
        .width(None)
        .build(kit);
    let interval_field = TextInput::new(&state.sched_interval)
        .on_edit(|s: &mut State| &mut s.sched_interval)
        .label("Interval (seconds)")
        .placeholder("3600")
        .width(None)
        .build(kit);
    let mut kinds = row().gap(8.0);
    for kind in ["scan", "rss", "backup"] {
        let kind_owned = kind.to_string();
        let selected = state.sched_kind == kind;
        kinds = kinds.child(
            Button::new(kind)
                .variant(if selected {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut State| s.sched_kind = kind_owned.clone())
                .build(kit),
        );
    }
    let add = Button::new("Add scheduled task")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| {
            let interval: i64 = s.sched_interval.text.trim().parse().unwrap_or(3600);
            let body = serde_json::json!({
                "name": s.sched_name.text.trim(),
                "kind": s.sched_kind,
                "interval_seconds": interval,
            })
            .to_string();
            crate::client::spawn_post_json("scheduled-tasks", body, |s, resp| {
                s.status = format!("scheduled task: {resp}");
            });
        })
        .build(kit);
    body = body.child(
        col()
            .w_full()
            .gap(8.0)
            .child(name_field)
            .child(interval_field)
            .child(kinds)
            .child(row().gap(8.0).child(add)),
    );

    if state.tasks.is_empty() {
        return body.child(components::empty_state(
            kit,
            "No scan runs yet",
            "Run a scan to populate the task history.",
        ));
    }

    let mut table = col()
        .w_full()
        .clip_rounded(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(header_row(kit))
        .child(Divider::horizontal().build(kit));

    for (i, task) in state.tasks.iter().enumerate() {
        if i > 0 {
            table = table.child(Divider::horizontal().build(kit));
        }
        table = table.child(table_row(kit, task));
    }

    body = body.child(table);
    body
}
