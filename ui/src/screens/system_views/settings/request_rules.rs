//! Request rules: whether requested titles skip the approval step.

use super::group;
use crate::State;
use rune::{El, col, text};
use rune_kit::{Kit, Switch};

pub fn load(_state: &State) {
    crate::client::spawn_get("settings/requests", |s, body| {
        crate::responses::apply_request_settings(s, &body)
    });
}

/// Flip one flag, then save both current values.
fn save(state: &mut State) {
    let body = serde_json::json!({
        "auto_approve": state.request_settings.auto_approve,
        "auto_approve_4k": state.request_settings.auto_approve_4k,
    })
    .to_string();
    crate::client::spawn_post_json(
        "settings/requests",
        body,
        |s, resp| match serde_json::from_str::<serde_json::Value>(&resp) {
            Ok(v) if v.get("error").is_none() => {
                crate::responses::apply_request_settings(s, &resp);
                s.status = "Request rules saved.".to_string();
            }
            Ok(v) => s.status = v["error"].as_str().unwrap_or(&resp).to_string(),
            Err(_) => s.status = resp,
        },
    );
}

pub fn view(state: &State, kit: &Kit) -> El {
    let auto = Switch::new(state.request_settings.auto_approve)
        .label("Auto-approve requests")
        .on_toggle(|s: &mut State| {
            s.request_settings.auto_approve = !s.request_settings.auto_approve;
            save(s);
        })
        .build(kit);
    let auto_4k = Switch::new(state.request_settings.auto_approve_4k)
        .label("Auto-approve 4K requests")
        .on_toggle(|s: &mut State| {
            s.request_settings.auto_approve_4k = !s.request_settings.auto_approve_4k;
            save(s);
        })
        .build(kit);

    group(kit, "Request rules", "")
        .child(col().w_full().gap(12.0).child(auto).child(auto_4k))
        .child(
            text(
                "An auto-approved request skips the approval step and goes straight to the \
                 search.",
            )
            .font(kit.ty.caption())
            .color(kit.c.text_muted)
            .wrap(),
        )
}
