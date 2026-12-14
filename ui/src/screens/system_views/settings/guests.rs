//! Settings > Guest links: create, inspect and revoke view-only invitations.

use super::{ChipAction, chips, group, labelled};
use crate::{State, components};
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

/// `GET /guest-links`: the invitations created so far.
pub fn load() {
    crate::client::spawn_get("guest-links", |s, body| {
        crate::responses::apply_guest_links(s, &body)
    });
}

fn status_label(link: &crate::GuestLinkRow) -> &'static str {
    if link.revoked {
        "Revoked"
    } else if link.expired {
        "Expired"
    } else if !link.active {
        "Used up"
    } else {
        "Active"
    }
}

fn revoke_button(kit: &Kit, link: &crate::GuestLinkRow) -> El {
    let id = link.id.clone();
    Button::new("Revoke")
        .variant(ButtonVariant::Danger)
        .on_press(move |_s: &mut State| {
            let id = id.clone();
            crate::client::spawn_delete(&format!("guest-links/{id}"), None, |s, resp| {
                let error = serde_json::from_str::<serde_json::Value>(&resp)
                    .ok()
                    .and_then(|v| v.get("error").and_then(|e| e.as_str().map(str::to_string)));
                if let Some(err) = error {
                    s.status = err;
                } else {
                    s.status = "Guest link revoked.".to_string();
                }
                load();
            });
        })
        .build(kit)
}

fn link_row(kit: &Kit, link: &crate::GuestLinkRow) -> El {
    let title = if link.scope == "item" && !link.item_title.is_empty() {
        link.item_title.clone()
    } else {
        "Whole library".to_string()
    };
    let label = if link.label.is_empty() {
        title.clone()
    } else {
        format!("{} · {}", link.label, title)
    };
    let uses = match link.max_uses {
        Some(max) => format!("{} of {} opens", link.uses, max),
        None => format!("{} opens", link.uses),
    };
    let per_ip = match link.max_per_ip {
        Some(max) => format!("{max} per address"),
        None => "address unlimited".to_string(),
    };
    let mut actions = row().gap(8.0);
    if !link.revoked {
        actions = actions.child(revoke_button(kit, link));
    }
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .px(12.0)
        .py(8.0)
        .radius(kit.radius.sm)
        .fill(kit.c.layer_02)
        .border(1.0, kit.c.border_base)
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(label)
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base)
                        .truncate(),
                )
                .child(
                    text(format!(
                        "{} · ends {} · {} · {}",
                        status_label(link),
                        crate::stamp_label(&link.expires_at),
                        uses,
                        per_ip
                    ))
                    .font(kit.ty.caption())
                    .color(kit.c.text_muted)
                    .truncate(),
                ),
        )
        .child(actions)
}

fn parse_int(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        trimmed.parse::<i64>().ok()
    }
}

fn create_form(state: &State, kit: &Kit) -> El {
    let label = labelled(
        kit,
        "Label",
        TextInput::new(&state.guest_label)
            .on_edit(|s: &mut State| &mut s.guest_label)
            .label("Label")
            .placeholder("Alice")
            .width(None)
            .build(kit),
    );
    let scopes = chips(
        kit,
        "What can they watch?",
        [("library", "Whole library"), ("item", "One title")].map(|(scope, title)| {
            let action: ChipAction = Box::new(move |s: &mut State| {
                s.guest_scope = scope.to_string();
            });
            (title.to_string(), state.guest_scope == scope, action)
        }),
    );
    let mut form = col().w_full().gap(8.0).child(label).child(scopes);
    if state.guest_scope == "item" {
        let entries = crate::catalog::entries(&state.library);
        let mut picker = row().w_full().flex_wrap().gap(8.0).items_center();
        if entries.is_empty() {
            picker = picker.child(
                text("No titles loaded yet.".to_string())
                    .font(kit.ty.caption())
                    .color(kit.c.text_muted),
            );
        }
        for entry in entries.iter().take(40) {
            let id = entry.first().id.clone();
            let title = entry.title().to_string();
            let selected = state.guest_item_id == id;
            let chosen = id.clone();
            picker = picker.child(
                Button::new(title)
                    .variant(if selected {
                        ButtonVariant::Contrast
                    } else {
                        ButtonVariant::Outline
                    })
                    .on_press(move |s: &mut State| {
                        s.guest_item_id = chosen.clone();
                    })
                    .build(kit),
            );
        }
        form = form.child(labelled(
            kit,
            "Title",
            col().w_full().child(picker).child(
                text(if state.guest_item_id.is_empty() {
                    "Pick a title.".to_string()
                } else {
                    format!("Selected: {}", state.guest_item_id)
                })
                .font(kit.ty.caption())
                .color(kit.c.text_muted),
            ),
        ));
    }
    let hours = labelled(
        kit,
        "Expires in hours",
        TextInput::new(&state.guest_hours)
            .on_edit(|s: &mut State| &mut s.guest_hours)
            .label("Expires in hours")
            .placeholder("24")
            .width(None)
            .build(kit),
    );
    let max_uses = labelled(
        kit,
        "Maximum opens (blank for unlimited)",
        TextInput::new(&state.guest_max_uses)
            .on_edit(|s: &mut State| &mut s.guest_max_uses)
            .label("Maximum opens (blank for unlimited)")
            .placeholder("1")
            .width(None)
            .build(kit),
    );
    let max_per_ip = labelled(
        kit,
        "Maximum viewers per address (blank for unlimited)",
        TextInput::new(&state.guest_max_per_ip)
            .on_edit(|s: &mut State| &mut s.guest_max_per_ip)
            .label("Maximum viewers per address (blank for unlimited)")
            .placeholder("1")
            .width(None)
            .build(kit),
    );
    let create = Button::new("Create link")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| {
            let hours = s.guest_hours.text.trim().parse::<f64>().unwrap_or(24.0);
            if s.guest_scope == "item" && s.guest_item_id.is_empty() {
                s.status = "Pick a title first.".to_string();
                return;
            }
            let max_uses = parse_int(&s.guest_max_uses.text);
            let max_per_ip = parse_int(&s.guest_max_per_ip.text);
            let mut body = serde_json::json!({
                "label": s.guest_label.text.trim(),
                "scope": s.guest_scope,
                "expires_hours": hours,
                "max_uses": max_uses,
                "max_per_ip": max_per_ip,
            });
            if s.guest_scope == "item" {
                body["item_id"] = serde_json::Value::String(s.guest_item_id.clone());
            }
            crate::client::spawn_post_json("guest-links", body.to_string(), |s, resp| {
                crate::responses::apply_guest_created(s, &resp);
            });
        })
        .build(kit);

    group(
        kit,
        "Create a guest link",
        "A guest can browse or watch the chosen target and save their own progress. Nothing else is editable.",
    )
    .child(form.child(hours).child(max_uses).child(max_per_ip))
    .child(row().gap(8.0).child(create))
}

pub fn view(state: &State, kit: &Kit) -> El {
    let mut page = col().w_full().gap(20.0).child(create_form(state, kit));
    if !state.guest_created_url.is_empty() {
        let url = state.guest_created_url.clone();
        let copy = Button::new("Copy link")
            .variant(ButtonVariant::Outline)
            .on_press(move |_s: &mut State| {
                crate::client::copy_text(&url);
            })
            .build(kit);
        page = page.child(
            group(
                kit,
                "New link",
                "Copy it now: the server only shows the token once.",
            )
            .child(
                text(state.guest_created_url.clone())
                    .font(kit.ty.mono)
                    .color(kit.c.text_base),
            )
            .child(copy),
        );
    }
    let mut list = col().w_full().gap(4.0);
    if state.guest_links.is_empty() {
        list = list.child(components::empty_state(
            kit,
            "No guest links yet",
            "Create one when you want to share something.",
        ));
    } else {
        for link in &state.guest_links {
            list = list.child(link_row(kit, link));
        }
    }
    page = page.child(
        group(
            kit,
            "Links",
            "Revoking refuses new requests and ends any open session at its next request.",
        )
        .child(list),
    );
    page
}
