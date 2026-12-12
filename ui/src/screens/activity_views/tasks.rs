use crate::{State, TaskRow, components, stamp_label};
use rune::{Color, Cx, El, Tx, col, row, text};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, Divider, Field, Kit, SegmentedControl, TextInput,
};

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
                .w(160.0)
                .font(kit.ty.small_medium)
                .color(kit.c.text_muted),
        )
        .child(
            text("Duration")
                .w(110.0)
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
            text(stamp_label(&task.started_at))
                .w(160.0)
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        )
        .child(
            text(duration_label(&task.started_at, task.finished_at.as_deref()).unwrap_or_default())
                .w(110.0)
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

/// How long a run took, or `None` while it has no end (`running`) and the field is absent.
fn duration_label(start: &str, end: Option<&str>) -> Option<String> {
    let start = crate::iso_seconds(start)?;
    let end = crate::iso_seconds(end?)?;
    let seconds = (end - start).max(0);
    Some(if seconds < 60 {
        format!("{seconds} s")
    } else if seconds < 3_600 {
        format!("{} min {} s", seconds / 60, seconds % 60)
    } else {
        format!("{} h {:02} min", seconds / 3_600, seconds % 3_600 / 60)
    })
}

/// The cadences offered in the form, in plain words. The seconds stay in the state.
const CADENCES: [(i64, &str); 4] = [
    (3_600, "Hourly"),
    (21_600, "Every 6 hours"),
    (86_400, "Daily"),
    (604_800, "Weekly"),
];

fn cadence_control(state: &State, kit: &Kit) -> El {
    let current: i64 = state.sched_interval.text.trim().parse().unwrap_or(86_400);
    let selected = CADENCES
        .iter()
        .position(|(seconds, _)| *seconds == current)
        .unwrap_or(2);
    SegmentedControl::new(
        &["Hourly", "Every 6 hours", "Daily", "Weekly"],
        Some(selected),
    )
    .label("How often")
    .width(Some(460.0))
    .on_pick(|s: &mut State, index: usize, _: &mut Tx| {
        if let Some((seconds, _)) = CADENCES.get(index) {
            s.sched_interval.text = seconds.to_string();
        }
    })
    .build(kit)
}

fn cadence_label(seconds: i64) -> String {
    match seconds {
        3_600 => "Every hour".to_string(),
        21_600 => "Every 6 hours".to_string(),
        86_400 => "Every day".to_string(),
        604_800 => "Every week".to_string(),
        _ if seconds >= 86_400 && seconds % 86_400 == 0 => {
            format!("Every {} days", seconds / 86_400)
        }
        _ if seconds >= 3_600 && seconds % 3_600 == 0 => {
            format!("Every {} hours", seconds / 3_600)
        }
        _ => format!("Every {seconds} seconds"),
    }
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "rss" => "RSS sync",
        "backup" => "Backup",
        _ => "Library scan",
    }
}

/// The jobs the user scheduled by hand, with when they last and next run.
fn scheduled_list(state: &State, kit: &Kit) -> El {
    let mut list = col().w_full().gap(8.0).child(
        text("Your scheduled jobs")
            .font(kit.ty.ui_medium)
            .color(kit.c.text_base),
    );
    if state.sched_tasks.is_empty() {
        return list.child(
            text("No job yet. Name one above, pick how often it runs, then add it.")
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );
    }
    for task in &state.sched_tasks {
        let id = task.id;
        let last = task
            .last_run
            .as_deref()
            .map(crate::stamp_label)
            .unwrap_or_else(|| "never ran".to_string());
        let next = task
            .next_run
            .as_deref()
            .map(crate::stamp_label)
            .unwrap_or_else(|| "not planned".to_string());
        list = list.child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .px(12.0)
                .py(8.0)
                .radius(kit.radius.sm)
                .fill(kit.c.layer_03)
                .border(1.0, kit.c.border_base)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(task.name.clone())
                                .font(kit.ty.body_medium)
                                .color(kit.c.text_base)
                                .truncate(),
                        )
                        .child(
                            text(format!(
                                "{} · {} · last run {last}",
                                kind_label(&task.kind),
                                cadence_label(task.interval_seconds)
                            ))
                            .font(kit.ty.small)
                            .color(kit.c.text_muted)
                            .truncate(),
                        )
                        .child(
                            text(format!("Next run {next}"))
                                .font(kit.ty.small)
                                .color(kit.c.text_faint)
                                .truncate(),
                        ),
                )
                .child(
                    Button::new("Delete")
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(move |s: &mut State| {
                            crate::client::spawn_delete(
                                &format!("scheduled-tasks/{id}"),
                                None,
                                |s, _| s.status = "Scheduled job removed".to_string(),
                            );
                            crate::client::spawn_get("scheduled-tasks", |s, body| {
                                crate::responses::apply_scheduled_tasks(s, &body);
                            });
                        })
                        .build(kit),
                ),
        );
    }
    list
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

    let mut body = col().gap(16.0).child(
        row()
            .w_full()
            .justify_between()
            .items_center()
            .child(
                text("Add a scheduled job")
                    .font(kit.ty.ui_medium)
                    .color(kit.c.text_base),
            )
            .child(
                Badge::new(format!("{} jobs", state.sched_tasks.len()))
                    .variant(BadgeVariant::Subtle)
                    .build(kit),
            ),
    );

    let name_field = Field::new()
        .label("Task name")
        .control(
            TextInput::new(&state.sched_name)
                .placeholder("Nightly scan")
                .width(None)
                .on_edit(|s: &mut State| &mut s.sched_name)
                .build(kit),
        )
        .build(kit);
    let interval_field = Field::new()
        .label("How often")
        .control(cadence_control(state, kit))
        .build(kit);
    let mut kinds = row().gap(8.0);
    for (kind, label) in [
        ("scan", "Library scan"),
        ("rss", "RSS sync"),
        ("backup", "Backup"),
    ] {
        let kind_owned = kind.to_string();
        let selected = state.sched_kind == kind;
        kinds = kinds.child(
            Button::new(label)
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
            let interval: i64 = s.sched_interval.text.trim().parse().unwrap_or(86_400);
            let body = serde_json::json!({
                "name": s.sched_name.text.trim(),
                "kind": s.sched_kind,
                "interval_seconds": interval,
            })
            .to_string();
            crate::client::spawn_post_json("scheduled-tasks", body, |s, _| {
                s.status = "Scheduled job added".to_string();
                crate::client::spawn_get("scheduled-tasks", |s, body| {
                    crate::responses::apply_scheduled_tasks(s, &body);
                });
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
    body = body.child(scheduled_list(state, kit));
    body = body.child(
        row()
            .w_full()
            .justify_between()
            .items_center()
            .child(
                text("Recent runs")
                    .font(kit.ty.ui_medium)
                    .color(kit.c.text_base),
            )
            .child(
                Badge::new(format!("{} runs", state.tasks.len()))
                    .variant(BadgeVariant::Subtle)
                    .build(kit),
            ),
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

#[cfg(test)]
mod tests {
    use super::{cadence_label, duration_label, kind_label};
    use crate::{date_label, stamp_label};

    #[test]
    fn stamps_read_as_date_and_time() {
        assert_eq!(
            stamp_label("2026-12-08T12:46:44.0622+00:00"),
            "8 Dec 2026, 12:46"
        );
        assert_eq!(stamp_label("not a date"), "not a date");
    }

    #[test]
    fn plain_dates_drop_the_time() {
        assert_eq!(date_label("2025-11-21"), "21 Nov 2025");
        assert_eq!(date_label("2025-11-21T20:00:00Z"), "21 Nov 2025");
        assert_eq!(date_label("soon"), "soon");
    }

    #[test]
    fn durations_read_in_the_largest_unit() {
        let start = "2026-12-08T12:46:00+00:00";
        assert_eq!(
            duration_label(start, Some("2026-12-08T12:46:12+00:00")).as_deref(),
            Some("12 s")
        );
        assert_eq!(
            duration_label(start, Some("2026-12-08T12:49:05+00:00")).as_deref(),
            Some("3 min 5 s")
        );
        assert_eq!(
            duration_label(start, Some("2026-12-08T14:00:00+00:00")).as_deref(),
            Some("1 h 14 min")
        );
        assert_eq!(duration_label(start, None), None);
    }

    #[test]
    fn cadences_read_in_plain_words() {
        assert_eq!(cadence_label(3_600), "Every hour");
        assert_eq!(cadence_label(86_400), "Every day");
        assert_eq!(cadence_label(172_800), "Every 2 days");
        assert_eq!(cadence_label(7_200), "Every 2 hours");
        assert_eq!(cadence_label(90), "Every 90 seconds");
        assert_eq!(kind_label("rss"), "RSS sync");
    }
}
