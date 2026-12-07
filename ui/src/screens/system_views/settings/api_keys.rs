//! API keys: the keys the MCP server and scripts use against `/api/v1`.
//!
//! The server returns a key once, on creation, and never again. The screen
//! shows that key in a field you can copy, and keeps only names and roles in
//! the list.

use super::{ChipAction, chips, group, labelled};
use crate::{State, components, responses::error_text};
use rune::{El, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

/// `GET /api/v1/api-keys`, admin only. The user list fills the owner choices.
pub fn load(_state: &State) {
    crate::client::spawn_get("api-keys", |s, b| crate::responses::apply_api_keys(s, &b));
    crate::client::spawn_get("users", |s, b| crate::responses::apply_users(s, &b));
}

fn delete_button(kit: &Kit, key: &crate::ApiKeyRow) -> El {
    let id = key.id;
    Button::new("Delete")
        .variant(ButtonVariant::Danger)
        .on_press(move |_s: &mut State| {
            let path = format!("api-keys/{id}");
            crate::client::spawn_delete(&path, None, |s, resp| {
                if let Some(err) = error_text(&resp) {
                    s.status = err;
                } else {
                    s.status = "API key deleted.".to_string();
                    load(s);
                }
            });
        })
        .build(kit)
}

fn key_row(kit: &Kit, key: &crate::ApiKeyRow) -> El {
    let owner = key
        .user_name
        .clone()
        .unwrap_or_else(|| "server key".to_string());
    let scope = if key.scope == "read" {
        "read only"
    } else {
        "read/write"
    };
    row()
        .w_full()
        .gap(8.0)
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
                    text(key.name.clone())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base)
                        .truncate(),
                )
                .child(
                    text(format!(
                        "{} · {} · {} · {}",
                        owner, scope, key.role, key.created_at
                    ))
                    .font(kit.ty.caption())
                    .color(kit.c.text_muted)
                    .truncate(),
                ),
        )
        .child(delete_button(kit, key))
}

fn user_chips(kit: &Kit, state: &State) -> El {
    let mut items: Vec<(String, bool, ChipAction)> = vec![(
        "Server key".to_string(),
        state.new_api_key_user.is_none(),
        Box::new(|s: &mut State| s.new_api_key_user = None),
    )];
    items.extend(state.users.iter().map(|user| {
        let id = user.id.clone();
        let active = state.new_api_key_user.as_deref() == Some(user.id.as_str());
        let action: ChipAction =
            Box::new(move |s: &mut State| s.new_api_key_user = Some(id.clone()));
        (format!("{} ({})", user.name, user.role), active, action)
    }));
    chips(kit, "User", items)
}

fn create_form(state: &State, kit: &Kit) -> El {
    let name = labelled(
        kit,
        "Key name",
        TextInput::new(&state.new_api_key_name)
            .on_edit(|s: &mut State| &mut s.new_api_key_name)
            .label("Key name")
            .placeholder("mcp")
            .width(None)
            .build(kit),
    );
    let owner = user_chips(kit, state);
    let scopes = chips(
        kit,
        "Scope",
        [("read", "Read only"), ("read_write", "Read/write")].map(|(value, label)| {
            let action: ChipAction = Box::new(move |s: &mut State| {
                s.new_api_key_scope = value.to_string();
            });
            (label.to_string(), state.new_api_key_scope == value, action)
        }),
    );
    let roles = chips(
        kit,
        "Role",
        ["user", "admin"].map(|role| {
            let action: ChipAction = Box::new(move |s: &mut State| {
                s.new_api_key_role = role.to_string();
            });
            (role.to_string(), state.new_api_key_role == role, action)
        }),
    );
    let mut fields = col()
        .w_full()
        .gap(8.0)
        .child(name)
        .child(owner)
        .child(scopes);
    if state.new_api_key_user.is_some() {
        fields = fields.child(
            text("This key acts as the user: same name, role and request quota.".to_string())
                .font(kit.ty.caption())
                .color(kit.c.text_muted)
                .wrap(),
        );
    } else {
        fields = fields.child(roles);
    }
    let create = Button::new("Create key")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| {
            let name = s.new_api_key_name.text.trim().to_string();
            if name.is_empty() {
                s.status = "Enter a key name.".to_string();
                return;
            }
            let body = serde_json::json!({
                "name": name,
                "role": s.new_api_key_role,
                "scope": s.new_api_key_scope,
                "user_id": s.new_api_key_user.clone(),
            })
            .to_string();
            crate::client::spawn_post_json("api-keys", body, |s, resp| {
                if let Some(err) = error_text(&resp) {
                    s.status = err;
                    return;
                }
                let key = serde_json::from_str::<serde_json::Value>(&resp)
                    .ok()
                    .and_then(|v| v.get("key").and_then(|k| k.as_str().map(str::to_string)))
                    .unwrap_or_default();
                s.new_api_key_secret = TextEdit::new(&key);
                s.new_api_key_name = TextEdit::new("");
                s.status = "Key created. Copy it now: the server never shows it again.".to_string();
                load(s);
            });
        })
        .build(kit);

    group(
        kit,
        "Create a key",
        "A read-only key can only send GET requests. Bind a key to a user, or leave it as a server key with its own role.",
    )
    .child(fields.child(row().gap(8.0).child(create)))
}

pub fn view(state: &State, kit: &Kit) -> El {
    if state.api_keys_denied {
        return group(
            kit,
            "API keys",
            "Keys for the MCP server, scripts and integrations.",
        )
        .child(
            text("Only an admin can see and create API keys.")
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .wrap(),
        );
    }

    let mut content = col().w_full().gap(20.0);

    if !state.new_api_key_secret.text.trim().is_empty() {
        content = content.child(
            group(
                kit,
                "Your new key",
                "Copy it now. The server stores the key and shows it only this once.",
            )
            .child(
                TextInput::new(&state.new_api_key_secret)
                    .on_edit(|s: &mut State| &mut s.new_api_key_secret)
                    .label("API key")
                    .width(None)
                    .build(kit),
            ),
        );
    }

    let mut list = col().w_full().gap(4.0);
    if state.api_keys.is_empty() {
        list = list.child(components::empty_state(
            kit,
            "No API keys",
            "Create a key to let the MCP server or a script call this server.",
        ));
    } else {
        for key in &state.api_keys {
            list = list.child(key_row(kit, key));
        }
    }
    content = content.child(
        group(
            kit,
            "API keys",
            "Keys for the MCP server, scripts and integrations. The server shows each key once.",
        )
        .child(list),
    );
    content.child(create_form(state, kit))
}
