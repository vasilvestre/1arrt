//! Users: accounts, roles, per-user permissions, request settings and quota.

use super::{ChipAction, chips, group, labelled};
use crate::{State, components};
use rune::{El, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Switch, TextInput};

/// `GET /users` and the profile names the request picker needs.
pub fn load(_state: &State) {
    crate::client::spawn_get("users", |s, b| crate::responses::apply_users(s, &b));
    crate::client::spawn_get("profiles", |s, b| crate::responses::apply_profiles(s, &b));
}

/// Fetch one user's permissions, request settings and quota in parallel.
pub fn load_user(id: &str) {
    let permissions = format!("users/{id}/permissions");
    crate::client::spawn_get(&permissions, |s, b| {
        crate::responses::apply_user_permissions(s, &b)
    });
    let settings = format!("users/{id}/settings");
    crate::client::spawn_get(&settings, |s, b| {
        crate::responses::apply_user_settings(s, &b);
        if let Some(us) = &s.user_settings {
            s.max_profile = us.max_quality_profile_id.clone().unwrap_or_default();
        }
    });
    let quota = format!("users/{id}/quota");
    crate::client::spawn_get(&quota, |s, b| {
        crate::responses::apply_user_quota(s, &b);
        if let Some(q) = &s.user_quota {
            s.quota_limit = TextEdit::new(&whole(q.limit_per_period));
            s.quota_days = TextEdit::new(&whole(q.period_days));
        }
    });
}

fn whole(n: i64) -> String {
    n.to_string()
}

/// The message of a `{"error": "..."}` body, if the reply is one.
fn error_text(resp: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(resp)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str().map(str::to_string)))
}

fn role_button(kit: &Kit, user: &crate::UserRow) -> El {
    let id = user.id.clone();
    let next_role = if user.role == "admin" {
        "user"
    } else {
        "admin"
    };
    let label = if user.role == "admin" {
        "Make user"
    } else {
        "Make admin"
    };
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .on_press(move |_s: &mut State| {
            let body = serde_json::json!({ "role": next_role }).to_string();
            let path = format!("users/{id}/role");
            crate::client::spawn_post_json(&path, body, |s, resp| {
                if let Some(err) = error_text(&resp) {
                    s.status = err;
                } else {
                    s.status = "Role changed.".to_string();
                    load(s);
                }
            });
        })
        .build(kit)
}

fn delete_button(kit: &Kit, user: &crate::UserRow) -> El {
    let id = user.id.clone();
    Button::new("Delete")
        .variant(ButtonVariant::Danger)
        .on_press(move |_s: &mut State| {
            let target = id.clone();
            let path = format!("users/{id}");
            crate::client::spawn_delete(&path, None, move |s, resp| {
                if let Some(err) = error_text(&resp) {
                    s.status = err;
                } else {
                    if s.admin_user == target {
                        s.admin_user.clear();
                        s.user_permissions = None;
                        s.user_settings = None;
                        s.user_quota = None;
                    }
                    s.status = "User deleted.".to_string();
                    load(s);
                }
            });
        })
        .build(kit)
}

fn user_row(kit: &Kit, user: &crate::UserRow, selected: bool) -> El {
    let id = user.id.clone();
    let manage = Button::new("Manage")
        .variant(if selected {
            ButtonVariant::Contrast
        } else {
            ButtonVariant::Outline
        })
        .on_press(move |s: &mut State| {
            s.admin_user = id.clone();
            s.user_permissions = None;
            s.user_settings = None;
            s.user_quota = None;
            s.max_profile.clear();
            s.quota_limit = TextEdit::new("");
            s.quota_days = TextEdit::new("");
            s.status.clear();
            load_user(&id);
        })
        .build(kit);

    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .px(12.0)
        .py(8.0)
        .radius(kit.radius.sm)
        .fill(if selected {
            kit.c.layer_03
        } else {
            kit.c.layer_02
        })
        .border(
            1.0,
            if selected {
                kit.c.bg_accent
            } else {
                kit.c.border_base
            },
        )
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(user.name.clone())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base)
                        .truncate(),
                )
                .child(
                    text(format!("{} · {}", user.role, user.auth_source))
                        .font(kit.ty.caption())
                        .color(kit.c.text_muted)
                        .truncate(),
                ),
        )
        .child(manage)
        .child(role_button(kit, user))
        .child(delete_button(kit, user))
}

fn create_form(state: &State, kit: &Kit) -> El {
    let name = labelled(
        kit,
        "New user name",
        TextInput::new(&state.new_user)
            .on_edit(|s: &mut State| &mut s.new_user)
            .label("New user name")
            .placeholder("alice")
            .width(None)
            .build(kit),
    );
    let password = labelled(
        kit,
        "New user password (empty for none)",
        TextInput::new(&state.new_user_password)
            .on_edit(|s: &mut State| &mut s.new_user_password)
            .label("New user password (empty for none)")
            .placeholder("password")
            .secure()
            .width(None)
            .build(kit),
    );
    let roles = chips(
        kit,
        "New user role",
        ["user", "admin"].map(|role| {
            let action: ChipAction = Box::new(move |s: &mut State| {
                s.new_user_role = role.to_string();
            });
            (role.to_string(), state.new_user_role == role, action)
        }),
    );
    let create = Button::new("Create user")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| {
            let name = s.new_user.text.trim().to_string();
            if name.is_empty() {
                s.status = "Enter a user name.".to_string();
                return;
            }
            let mut body = serde_json::json!({
                "name": name,
                "role": s.new_user_role,
            });
            let password = s.new_user_password.text.clone();
            if !password.trim().is_empty() {
                body["password"] = serde_json::Value::String(password);
            }
            crate::client::spawn_post_json("users", body.to_string(), |s, resp| {
                if let Some(err) = error_text(&resp) {
                    s.status = err;
                } else {
                    s.status = "User created.".to_string();
                    s.new_user = TextEdit::new("");
                    s.new_user_password = TextEdit::new("").secure();
                    load(s);
                }
            });
        })
        .build(kit);

    group(kit, "Create a user", "")
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(name)
                .child(password)
                .child(roles),
        )
        .child(row().gap(8.0).child(create))
}

fn save_permissions(state: &mut State) {
    let Some(perms) = &state.user_permissions else {
        return;
    };
    let id = state.admin_user.clone();
    let body = serde_json::json!({
        "allow_delete_media": perms.allow_delete_media,
        "allow_download": perms.allow_download,
    })
    .to_string();
    crate::client::spawn_post_json(&format!("users/{id}/permissions"), body, |s, resp| {
        if let Some(err) = error_text(&resp) {
            s.status = err;
        } else {
            crate::responses::apply_user_permissions(s, &resp);
            s.status = "Permissions saved.".to_string();
        }
    });
}

fn permissions_group(state: &State, kit: &Kit) -> Option<El> {
    let perms = state.user_permissions.as_ref()?;
    let allow_delete = Switch::new(perms.allow_delete_media)
        .label("Allow deleting media")
        .on_toggle(|s: &mut State| {
            if let Some(p) = &mut s.user_permissions {
                p.allow_delete_media = !p.allow_delete_media;
            }
            save_permissions(s);
        })
        .build(kit);
    let allow_download = Switch::new(perms.allow_download)
        .label("Allow downloads")
        .on_toggle(|s: &mut State| {
            if let Some(p) = &mut s.user_permissions {
                p.allow_download = !p.allow_download;
            }
            save_permissions(s);
        })
        .build(kit);
    Some(
        group(
            kit,
            "Permissions",
            "What this user may do beyond playing media.",
        )
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(allow_delete)
                .child(allow_download),
        ),
    )
}

fn save_settings(state: &mut State) {
    let Some(us) = &state.user_settings else {
        return;
    };
    let id = state.admin_user.clone();
    let max_rating = us.max_rating.clone();
    let can_request = us.can_request;
    let can_request_4k = us.can_request_4k;
    let profile = serde_json::Value::String(state.max_profile.clone());
    let body = serde_json::json!({
        "can_request": can_request,
        "can_request_4k": can_request_4k,
        "max_quality_profile_id": profile,
        "max_rating": max_rating,
    })
    .to_string();
    crate::client::spawn_post_json(&format!("users/{id}/settings"), body, |s, resp| {
        if let Some(err) = error_text(&resp) {
            s.status = err;
        } else {
            crate::responses::apply_user_settings(s, &resp);
            if let Some(us) = &s.user_settings {
                s.max_profile = us.max_quality_profile_id.clone().unwrap_or_default();
            }
            s.status = "Request access saved.".to_string();
        }
    });
}

fn save_quota(state: &mut State) {
    let Ok(limit) = state.quota_limit.text.trim().parse::<i64>() else {
        state.status = "Quota limit must be a whole number.".to_string();
        return;
    };
    let Ok(days) = state.quota_days.text.trim().parse::<i64>() else {
        state.status = "Quota period must be a whole number.".to_string();
        return;
    };
    let id = state.admin_user.clone();
    let body = serde_json::json!({
        "limit_per_period": limit,
        "period_days": days,
    })
    .to_string();
    crate::client::spawn_post_json(&format!("users/{id}/quota"), body, |s, resp| {
        if let Some(err) = error_text(&resp) {
            s.status = err;
        } else {
            crate::responses::apply_user_quota(s, &resp);
            s.status = "Quota saved.".to_string();
        }
    });
}

fn requests_group(state: &State, kit: &Kit) -> Option<El> {
    let us = state.user_settings.as_ref()?;
    let can_request = Switch::new(us.can_request)
        .label("Can request")
        .on_toggle(|s: &mut State| {
            if let Some(us) = &mut s.user_settings {
                us.can_request = !us.can_request;
            }
        })
        .build(kit);
    let can_request_4k = Switch::new(us.can_request_4k)
        .label("Can request 4K")
        .on_toggle(|s: &mut State| {
            if let Some(us) = &mut s.user_settings {
                us.can_request_4k = !us.can_request_4k;
            }
        })
        .build(kit);
    let profiles = chips(kit, "Maximum quality profile", {
        let mut items: Vec<(String, bool, ChipAction)> = Vec::new();
        items.push((
            "No cap".to_string(),
            state.max_profile.is_empty(),
            Box::new(|s: &mut State| s.max_profile.clear()),
        ));
        for profile in &state.profiles {
            let value = profile.id.clone();
            items.push((
                profile.name.clone(),
                state.max_profile == profile.id,
                Box::new(move |s: &mut State| s.max_profile = value.clone()),
            ));
        }
        items
    });
    let save_access = Button::new("Save request access")
        .variant(ButtonVariant::Submit)
        .on_press(save_settings)
        .build(kit);
    let limit = labelled(
        kit,
        "Quota limit per period",
        TextInput::new(&state.quota_limit)
            .on_edit(|s: &mut State| &mut s.quota_limit)
            .label("Quota limit per period")
            .placeholder("10")
            .width(None)
            .build(kit),
    );
    let days = labelled(
        kit,
        "Quota period (days)",
        TextInput::new(&state.quota_days)
            .on_edit(|s: &mut State| &mut s.quota_days)
            .label("Quota period (days)")
            .placeholder("30")
            .width(None)
            .build(kit),
    );
    let save_quota_button = Button::new("Save quota")
        .variant(ButtonVariant::Submit)
        .on_press(save_quota)
        .build(kit);

    let mut requests = col()
        .w_full()
        .gap(12.0)
        .child(can_request)
        .child(can_request_4k)
        .child(profiles);
    if state.profiles.is_empty() {
        requests = requests.child(
            text("Quality profiles need the arr build.")
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .wrap(),
        );
    }
    requests = requests.child(row().gap(8.0).child(save_access));
    Some(
        group(
            kit,
            "Requests and quota",
            "What this user may request, the highest quality they may ask for, and how many \
             requests they may make over a period.",
        )
        .child(requests)
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(limit)
                .child(days)
                .child(row().gap(8.0).child(save_quota_button)),
        ),
    )
}

pub fn view(state: &State, kit: &Kit) -> El {
    let mut list = col().w_full().gap(4.0);
    if state.users.is_empty() {
        list = list.child(components::empty_state(
            kit,
            "No users",
            "Create an account below to let someone sign in.",
        ));
    } else {
        for user in &state.users {
            list = list.child(user_row(kit, user, state.admin_user == user.id));
        }
    }
    let users = group(
        kit,
        "Users",
        "Accounts allowed to sign in, their roles and what each one may do.",
    )
    .child(list)
    .child(create_form(state, kit));

    let mut content = col().w_full().gap(20.0).child(users);
    if !state.admin_user.is_empty() {
        if let Some(group) = permissions_group(state, kit) {
            content = content.child(group);
        }
        if let Some(group) = requests_group(state, kit) {
            content = content.child(group);
        }
    }
    content
}
