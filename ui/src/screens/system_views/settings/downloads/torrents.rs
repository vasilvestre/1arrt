//! The download client's health, torrents and per-tracker statistics.

use super::super::{ChipAction, chips, group};
use crate::{ClientHealth, State, components};
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

/// Fetch the health, torrents and tracker stats of the selected client.
pub fn load(state: &State) {
    let name = state.admin_client.trim().to_string();
    if name.is_empty() {
        return;
    }
    let health = format!("download-clients/{name}/health");
    crate::client::spawn_get(&health, |s, body| {
        crate::responses::apply_client_health(s, &body);
        note_admin_only(s, &body);
    });
    let torrents = format!("download-clients/{name}/torrents");
    crate::client::spawn_get(&torrents, |s, body| {
        crate::responses::apply_torrents(s, &body);
        note_admin_only(s, &body);
    });
    let trackers = format!("download-clients/{name}/tracker-stats");
    crate::client::spawn_get(&trackers, |s, body| {
        crate::responses::apply_tracker_stats(s, &body);
        note_admin_only(s, &body);
    });
}

/// Torrents and tracker stats need an admin; the backend answers 403 with `{"error": ...}`.
fn note_admin_only(state: &mut State, body: &str) {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body)
        && let Some(error) = v.get("error").and_then(|e| e.as_str())
    {
        state.status = error.to_string();
    }
}

/// Bytes as `1.2 GB`, `850 MB` or `12 KB`.
fn bytes(n: u64) -> String {
    let mut value = n as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < 4 {
        value /= 1024.0;
        unit += 1;
    }
    let units = ["B", "KB", "MB", "GB", "TB"];
    if unit == 0 {
        return format!("{n} B");
    }
    let number = format!("{value:.1}");
    format!("{} {}", number.trim_end_matches(".0"), units[unit])
}

fn speed(n: u64) -> String {
    format!("{}/s", bytes(n))
}

fn health_line(health: &ClientHealth) -> String {
    if let Some(error) = &health.error {
        return format!("{}: {error}", health.name);
    }
    let state = if health.reachable {
        "reachable"
    } else {
        "unreachable"
    };
    let mut line = format!("{}: {state}", health.name);
    if let Some(version) = &health.app_version {
        line.push_str(&format!(", version {version}"));
    }
    line.push_str(&format!(
        ", down {}, up {}",
        speed(health.dl_speed),
        speed(health.up_speed)
    ));
    line
}

pub fn view(state: &State, kit: &Kit) -> El {
    col()
        .w_full()
        .gap(16.0)
        .child(picker(state, kit))
        .child(torrents_group(state, kit))
        .child(trackers_group(state, kit))
}

fn picker(state: &State, kit: &Kit) -> El {
    let mut items: Vec<(String, bool, ChipAction)> = Vec::new();
    for name in &state.download_clients {
        let value = name.clone();
        let active = state.admin_client == *name;
        let action: ChipAction = Box::new(move |s: &mut State| {
            s.admin_client = value.clone();
            load(s);
        });
        items.push((name.clone(), active, action));
    }

    let refresh = Button::new("Refresh")
        .variant(ButtonVariant::Outline)
        .on_press(|s: &mut State| load(s))
        .build(kit);

    let health = match &state.client_health {
        Some(health) => health_line(health),
        None => "No health reported yet.".to_string(),
    };

    let mut body = group(
        kit,
        "Download client",
        "Pick a client to see its health, torrents and trackers.",
    );
    if state.download_clients.is_empty() {
        body = body.child(
            text("No download clients configured yet. Add one under Downloads.".to_string())
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .wrap(),
        );
    } else {
        body = body.child(chips(kit, "Client", items));
    }
    body.child(
        row()
            .w_full()
            .gap(12.0)
            .center_y()
            .child(
                text(health)
                    .grow(1.0)
                    .min_w(0.0)
                    .font(kit.ty.small)
                    .color(kit.c.text_muted)
                    .wrap(),
            )
            .child(refresh),
    )
}

fn torrents_group(state: &State, kit: &Kit) -> El {
    let mut card = group(kit, "Torrents", "Every torrent the client reports.");
    if state.torrents.is_empty() {
        card = card.child(components::empty_state(
            kit,
            "No torrents",
            "Pick a client, then press Refresh.",
        ));
    } else {
        card = card
            .child(torrent_header(kit))
            .child(torrent_rows(state, kit));
    }
    card
}

fn torrent_header(kit: &Kit) -> El {
    row()
        .w_full()
        .gap(8.0)
        .px(10.0)
        .py(4.0)
        .child(
            text("Name".to_string())
                .grow(1.0)
                .min_w(0.0)
                .font(kit.ty.small_medium)
                .color(kit.c.text_muted),
        )
        .child(header_cell(kit, "State", 90.0))
        .child(header_cell(kit, "Progress", 60.0))
        .child(header_cell(kit, "Ratio", 50.0))
        .child(header_cell(kit, "Size", 70.0))
        .child(header_cell(kit, "Down", 80.0))
        .child(header_cell(kit, "Up", 80.0))
}

fn header_cell(kit: &Kit, title: &str, width: f32) -> El {
    text(title.to_string())
        .w(width)
        .font(kit.ty.small_medium)
        .color(kit.c.text_muted)
}

fn torrent_rows(state: &State, kit: &Kit) -> El {
    let mut list = col().w_full().gap(4.0);
    for (index, torrent) in state.torrents.iter().enumerate() {
        list = list.child(
            row()
                .w_full()
                .key(format!("torrent-{index}"))
                .gap(8.0)
                .center_y()
                .px(10.0)
                .py(6.0)
                .radius(kit.radius.sm)
                .fill(kit.c.layer_03)
                .border(1.0, kit.c.border_base)
                .child(
                    text(torrent.name.clone())
                        .grow(1.0)
                        .min_w(0.0)
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .truncate(),
                )
                .child(cell(kit, &torrent.state, 90.0))
                .child(cell(
                    kit,
                    &format!("{:.1}%", torrent.progress * 100.0),
                    60.0,
                ))
                .child(cell(kit, &format!("{:.2}", torrent.ratio), 50.0))
                .child(cell(kit, &bytes(torrent.size), 70.0))
                .child(cell(kit, &speed(torrent.dlspeed), 80.0))
                .child(cell(kit, &speed(torrent.upspeed), 80.0)),
        );
    }
    list
}

fn cell(kit: &Kit, value: &str, width: f32) -> El {
    text(value.to_string())
        .w(width)
        .font(kit.ty.mono)
        .color(kit.c.text_muted)
        .truncate()
}

fn trackers_group(state: &State, kit: &Kit) -> El {
    let mut card = group(kit, "Trackers", "Aggregated per tracker host.");
    if state.tracker_stats.is_empty() {
        card = card.child(components::empty_state(
            kit,
            "No tracker statistics",
            "Pick a client, then press Refresh.",
        ));
    } else {
        card = card
            .child(tracker_header(kit))
            .child(tracker_rows(state, kit));
    }
    card
}

fn tracker_header(kit: &Kit) -> El {
    row()
        .w_full()
        .gap(8.0)
        .px(10.0)
        .py(4.0)
        .child(
            text("Host".to_string())
                .grow(1.0)
                .min_w(0.0)
                .font(kit.ty.small_medium)
                .color(kit.c.text_muted),
        )
        .child(header_cell(kit, "Torrents", 80.0))
        .child(header_cell(kit, "Size", 80.0))
        .child(header_cell(kit, "Avg ratio", 80.0))
}

fn tracker_rows(state: &State, kit: &Kit) -> El {
    let mut list = col().w_full().gap(4.0);
    for (index, tracker) in state.tracker_stats.iter().enumerate() {
        list = list.child(
            row()
                .w_full()
                .key(format!("tracker-{index}"))
                .gap(8.0)
                .center_y()
                .px(10.0)
                .py(6.0)
                .radius(kit.radius.sm)
                .fill(kit.c.layer_03)
                .border(1.0, kit.c.border_base)
                .child(
                    text(tracker.host.clone())
                        .grow(1.0)
                        .min_w(0.0)
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .truncate(),
                )
                .child(cell(kit, &tracker.torrents.to_string(), 80.0))
                .child(cell(kit, &bytes(tracker.size), 80.0))
                .child(cell(kit, &format!("{:.2}", tracker.average_ratio), 80.0)),
        );
    }
    list
}
