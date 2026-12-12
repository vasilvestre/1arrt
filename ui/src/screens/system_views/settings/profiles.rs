//! Quality profiles: the resolution and language rules a grab is scored
//! against. Built-in profiles are read-only; anything saved here lands in the
//! `profiles` table under an id the request form stores.

use super::group;
use crate::{State, profile_plan};
use rune::{El, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

pub fn load(_state: &State) {
    crate::client::spawn_get("profiles", |s, body| {
        crate::responses::apply_profiles(s, &body)
    });
}

pub fn view(state: &State, kit: &Kit) -> El {
    let mut list = col().w_full().gap(10.0);
    for profile in &state.profiles {
        list = list.child(profile_row(state, kit, profile));
    }
    group(
        kit,
        "Quality profiles",
        "Resolution and language rules a grab must pass.",
    )
    .child(list)
    .child(editor(state, kit))
}

fn profile_row(state: &State, kit: &Kit, profile: &crate::ProfileInfo) -> El {
    let id = profile.id.clone();
    let mut actions = row().gap(8.0).child(
        Button::new("Edit")
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| edit(s, &id))
            .build(kit),
    );
    if !profile.builtin {
        let id = profile.id.clone();
        actions = actions.child(
            Button::new("Delete")
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut State| delete(s, &id))
                .build(kit),
        );
    }
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(profile.name.clone())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    text(format!(
                        "{} · {}",
                        profile.id,
                        profile_plan(state.lang, profile)
                    ))
                    .font(kit.ty.caption())
                    .color(kit.c.text_muted)
                    .wrap(),
                ),
        )
        .child(actions)
}

/// Load one profile into the editor.
fn edit(state: &mut State, id: &str) {
    let Some(profile) = state.profiles.iter().find(|p| p.id == id).cloned() else {
        return;
    };
    state.profile_form = crate::ProfileForm {
        id: profile.id,
        name: TextEdit::new(&profile.name),
        cutoff: TextEdit::new(profile.cutoff.unwrap_or_default()),
        allowed: TextEdit::new(profile.qualities.join(", ")),
        required_audio: TextEdit::new(profile.required_audio.join(", ")),
        tiers: profile
            .tiers
            .iter()
            .map(|tier| crate::TierForm {
                name: TextEdit::new(tier.name.clone().unwrap_or_default()),
                score: TextEdit::new(tier.score.to_string()),
                audio: TextEdit::new(tier.audio.join(", ")),
                subs: TextEdit::new(tier.subs.join(", ")),
            })
            .collect(),
    };
    state.status.clear();
}

fn delete(_state: &mut State, id: &str) {
    let path = format!("profiles/{id}");
    let name = id.to_string();
    crate::client::spawn_delete(&path, None, move |s, resp| match error_text(&resp) {
        Some(err) => s.status = err,
        None => {
            s.status = format!("Deleted {name}.");
            load(s);
        }
    });
}

fn editor(state: &State, kit: &Kit) -> El {
    let form = &state.profile_form;
    let title = if form.id.is_empty() {
        "New profile"
    } else {
        "Editing a profile"
    };
    let mut tiers = col().w_full().gap(12.0);
    for (index, tier) in form.tiers.iter().enumerate() {
        tiers = tiers.child(tier_row(kit, index, tier));
    }

    let save = Button::new("Save profile")
        .variant(ButtonVariant::Submit)
        .on_press(save)
        .build(kit);
    let reset = Button::new("Clear")
        .variant(ButtonVariant::GhostMuted)
        .on_press(|s: &mut State| {
            s.profile_form = crate::ProfileForm::default();
            s.status.clear();
        })
        .build(kit);
    let add_tier = Button::new("Add language tier")
        .variant(ButtonVariant::Ghost)
        .on_press(|s: &mut State| {
            s.profile_form.tiers.push(crate::TierForm::default());
        })
        .build(kit);

    col()
        .w_full()
        .gap(12.0)
        .pt(16.0)
        .child(
            text(title.to_string())
                .font(kit.ty.body_medium)
                .color(kit.c.text_base),
        )
        .child(
            text(
                "The first tier a release satisfies adds its score and wins. \
                 Audio reads spoken tags, subtitles read VOSTFR and SUBFRENCH. \
                 A release matching no tier is rejected.",
            )
            .font(kit.ty.caption())
            .color(kit.c.text_muted)
            .wrap(),
        )
        .child(field(
            kit,
            "Name",
            TextInput::new(&form.name)
                .on_edit(|s: &mut State| &mut s.profile_form.name)
                .placeholder("French 1080p")
                .width(None)
                .build(kit),
        ))
        .child(field(
            kit,
            "Cutoff",
            TextInput::new(&form.cutoff)
                .on_edit(|s: &mut State| &mut s.profile_form.cutoff)
                .placeholder("1080p")
                .width(None)
                .build(kit),
        ))
        .child(field(
            kit,
            "Allowed qualities (comma separated, best last)",
            TextInput::new(&form.allowed)
                .on_edit(|s: &mut State| &mut s.profile_form.allowed)
                .placeholder("720p, 1080p")
                .width(None)
                .build(kit),
        ))
        .child(field(
            kit,
            "Required audio (comma separated codes, empty for none)",
            TextInput::new(&form.required_audio)
                .on_edit(|s: &mut State| &mut s.profile_form.required_audio)
                .placeholder("fr")
                .width(None)
                .build(kit),
        ))
        .child(tiers)
        .child(add_tier)
        .child(row().gap(8.0).child(save).child(reset))
}

fn tier_row(kit: &Kit, index: usize, tier: &crate::TierForm) -> El {
    let remove = Button::new("Remove")
        .variant(ButtonVariant::GhostMuted)
        .on_press(move |s: &mut State| {
            if index < s.profile_form.tiers.len() {
                s.profile_form.tiers.remove(index);
            }
        })
        .build(kit);
    row()
        .w_full()
        .gap(8.0)
        .items_end()
        .child(field(
            kit,
            "Tier name",
            TextInput::new(&tier.name)
                .on_edit(move |s: &mut State| &mut s.profile_form.tiers[index].name)
                .placeholder("VF")
                .width(None)
                .build(kit),
        ))
        .child(field(
            kit,
            "Score",
            TextInput::new(&tier.score)
                .on_edit(move |s: &mut State| &mut s.profile_form.tiers[index].score)
                .placeholder("30")
                .width(Some(72.0))
                .build(kit),
        ))
        .child(field(
            kit,
            "Audio languages",
            TextInput::new(&tier.audio)
                .on_edit(move |s: &mut State| &mut s.profile_form.tiers[index].audio)
                .placeholder("fr")
                .width(None)
                .build(kit),
        ))
        .child(field(
            kit,
            "Subtitle languages",
            TextInput::new(&tier.subs)
                .on_edit(move |s: &mut State| &mut s.profile_form.tiers[index].subs)
                .placeholder("fr")
                .width(None)
                .build(kit),
        ))
        .child(remove)
}

fn field(kit: &Kit, label: &str, control: El) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(
            text(label.to_string())
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        )
        .child(control)
}

fn save(state: &mut State) {
    let form = &state.profile_form;
    let tiers: Vec<serde_json::Value> = form
        .tiers
        .iter()
        .filter(|tier| {
            !tier.name.text.trim().is_empty()
                || !tier.audio.text.trim().is_empty()
                || !tier.subs.text.trim().is_empty()
        })
        .map(|tier| {
            let name = tier.name.text.trim();
            serde_json::json!({
                "name": if name.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(name.to_string()) },
                "score": tier.score.text.trim().parse::<i32>().unwrap_or(0),
                "audio": codes(&tier.audio.text),
                "subs": codes(&tier.subs.text),
            })
        })
        .collect();
    let body = serde_json::json!({
        "id": form.id,
        "name": form.name.text.trim(),
        "cutoff": form.cutoff.text.trim(),
        "allowed": codes(&form.allowed.text),
        "required_audio": codes(&form.required_audio.text),
        "language_tiers": tiers,
    })
    .to_string();
    crate::client::spawn_post_json("profiles", body, |s, resp| match error_text(&resp) {
        Some(err) => s.status = err,
        None => {
            s.status = "Profile saved.".to_string();
            s.profile_form = crate::ProfileForm::default();
            load(s);
        }
    });
}

/// Split `fr, en` into language or quality codes.
fn codes(text: &str) -> Vec<String> {
    text.split([',', ';', ' '])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn error_text(resp: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(resp).ok()?;
    value["error"].as_str().map(str::to_string)
}
