//! Webhooks called when something is grabbed, imported or fails.

use super::{ChipAction, chips, group};
use crate::State;
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

/// `/api/v1/plugins`: the loaded plugins and the notification targets they can bind to.
pub fn load(_state: &State) {
    crate::client::spawn_get("plugins", |s, body| {
        crate::responses::apply_plugins(s, &body)
    });
}

fn bind(target_id: i64, plugin: Option<String>) -> ChipAction {
    Box::new(move |_s: &mut State| {
        let body = serde_json::json!({
            "notification_id": target_id,
            "plugin": plugin,
        })
        .to_string();
        crate::client::spawn_post_json("plugins", body, |s, resp| {
            s.status = format!("plugin binding: {resp}");
            load(s);
        });
    })
}

fn plugins(state: &State, kit: &Kit) -> El {
    let mut available = col().w_full().gap(4.0);
    if state.plugins.is_empty() {
        available = available.child(
            text("No plugins loaded.")
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );
    } else {
        for plugin in &state.plugins {
            let detail = if plugin.loaded {
                "loaded".to_string()
            } else {
                plugin
                    .error
                    .clone()
                    .unwrap_or_else(|| "not loaded".to_string())
            };
            available = available.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        text(plugin.name.clone())
                            .grow(1.0)
                            .min_w(0.0)
                            .font(kit.ty.body)
                            .color(kit.c.text_base)
                            .truncate(),
                    )
                    .child(text(detail).font(kit.ty.small).color(kit.c.text_muted)),
            );
        }
    }

    let mut targets = col().w_full().gap(12.0);
    for target in &state.plugin_targets {
        let mut items: Vec<(String, bool, ChipAction)> = Vec::new();
        items.push((
            "Default body".to_string(),
            target.plugin.is_none(),
            bind(target.id, None),
        ));
        for plugin in state.plugins.iter().filter(|p| p.loaded) {
            let active = target.plugin.as_deref() == Some(plugin.name.as_str());
            items.push((
                plugin.name.clone(),
                active,
                bind(target.id, Some(plugin.name.clone())),
            ));
        }
        targets = targets.child(chips(kit, &target.name, items));
    }

    group(
        kit,
        "Plugins",
        "Bind a loaded plugin to each notification target.",
    )
    .child(available)
    .child(targets)
}

pub fn view(state: &State, kit: &Kit) -> El {
    let name_field = TextInput::new(&state.notif_name)
        .on_edit(|s: &mut State| &mut s.notif_name)
        .label("Name")
        .placeholder("Discord webhook")
        .width(None)
        .build(kit);
    let url_field = TextInput::new(&state.notif_url)
        .on_edit(|s: &mut State| &mut s.notif_url)
        .label("Webhook URL")
        .placeholder("https://example.com/hook")
        .width(None)
        .build(kit);
    let events_field = TextInput::new(&state.notif_events)
        .on_edit(|s: &mut State| &mut s.notif_events)
        .label("Events (comma)")
        .placeholder("grab,import,failure")
        .width(None)
        .build(kit);
    let add = Button::new("Add webhook")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| {
            let events: Vec<String> = s
                .notif_events
                .text
                .split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect();
            let body = serde_json::json!({
                "name": s.notif_name.text.trim(),
                "url": s.notif_url.text.trim(),
                "events": events,
            })
            .to_string();
            crate::client::spawn_post_json("notifications", body, |s, resp| {
                s.status = format!("notification: {resp}");
            });
        })
        .build(kit);
    let mut page = col().w_full().gap(16.0).child(
        group(kit, "Add a webhook", "")
            .child(
                col()
                    .gap(8.0)
                    .child(name_field)
                    .child(url_field)
                    .child(events_field),
            )
            .child(row().gap(8.0).child(add)),
    );
    if !state.plugins.is_empty() || !state.plugin_targets.is_empty() {
        page = page.child(plugins(state, kit));
    }
    page
}
