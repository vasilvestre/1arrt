//! Webhooks called when something is grabbed, imported or fails.

use super::group;
use crate::State;
use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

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
    group(kit, "Add a webhook", "")
        .child(
            col()
                .gap(8.0)
                .child(name_field)
                .child(url_field)
                .child(events_field),
        )
        .child(row().gap(8.0).child(add))
}
