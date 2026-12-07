use super::{ChipAction, chips, group, labelled};
use crate::State;
use crate::i18n::Lang;
use rune::{El, col, row};
use rune_kit::{Badge, Button, ButtonVariant, Callout, Kit, TextInput};

pub fn view(state: &State, kit: &Kit) -> El {
    let mut page = col()
        .w_full()
        .gap(16.0)
        .child(
            group(kit, "Interface", "")
                .child(language(state, kit))
                .child(theme_picker(state, kit))
                .child(appearance_picker(state, kit))
                .child(layout_picker(state, kit))
                .child(mode_picker(state, kit)),
        )
        .child(
            group(
                kit,
                "Branding",
                "Shown to Jellyfin-compatible clients and on the login screen.",
            )
            .child(branding(state, kit)),
        );
    if state.caps.media {
        page = page.child(group(kit, "Metadata", "").child(metadata(state, kit)));
    }
    let (allocator, workers) = state
        .performance
        .clone()
        .unwrap_or_else(|| ("unknown".to_string(), 0));
    page.child(
        group(
            kit,
            "Server",
            "Chosen when the server was built. Build with --features jemalloc to cut allocator lock contention.",
        )
        .child(
            row()
                .gap(8.0)
                .child(Badge::new(format!("allocator: {allocator}")).build(kit))
                .child(Badge::new(format!("workers: {workers}")).build(kit)),
        ),
    )
}

pub fn language(state: &State, kit: &Kit) -> El {
    chips(
        kit,
        "Language",
        [Lang::En, Lang::Fr, Lang::Es, Lang::De].map(|lang| {
            let action: ChipAction = Box::new(move |s: &mut State| s.lang = lang);
            (lang.label().to_string(), state.lang == lang, action)
        }),
    )
}

/// Color scheme, applied at once and persisted alongside branding.
pub fn theme_picker(state: &State, kit: &Kit) -> El {
    chips(
        kit,
        "Theme",
        crate::theme::THEMES.map(|name| {
            let (dark, layout, mode) = (
                state.ui_dark,
                state.ui_layout.clone(),
                state.ui_mode.clone(),
            );
            let action: ChipAction =
                Box::new(move |s: &mut State| save_appearance(s, name, dark, &layout, &mode));
            (name.to_string(), state.ui_theme == name, action)
        }),
    )
}

/// Dark or light, applied at once and persisted alongside branding.
pub fn appearance_picker(state: &State, kit: &Kit) -> El {
    chips(
        kit,
        "Appearance",
        [("Dark", true), ("Light", false)].map(|(label, dark)| {
            let (theme, layout, mode) = (
                state.ui_theme.clone(),
                state.ui_layout.clone(),
                state.ui_mode.clone(),
            );
            let action: ChipAction =
                Box::new(move |s: &mut State| save_appearance(s, &theme, dark, &layout, &mode));
            (label.to_string(), state.ui_dark == dark, action)
        }),
    )
}

/// Home layout, applied at once and persisted alongside branding.
pub fn layout_picker(state: &State, kit: &Kit) -> El {
    chips(
        kit,
        "Home layout",
        crate::theme::LAYOUTS.map(|name| {
            let (theme, dark, mode) =
                (state.ui_theme.clone(), state.ui_dark, state.ui_mode.clone());
            let action: ChipAction =
                Box::new(move |s: &mut State| save_appearance(s, &theme, dark, name, &mode));
            (name.to_string(), state.ui_layout == name, action)
        }),
    )
}

/// Whether this server is also watched here, or only ever through a real Jellyfin
/// client, applied at once and persisted alongside branding.
pub fn mode_picker(state: &State, kit: &Kit) -> El {
    chips(
        kit,
        "Point of entry",
        [("Watch here", "full"), ("Manage only", "admin")].map(|(label, mode)| {
            let (theme, dark, layout) = (
                state.ui_theme.clone(),
                state.ui_dark,
                state.ui_layout.clone(),
            );
            let action: ChipAction =
                Box::new(move |s: &mut State| save_appearance(s, &theme, dark, &layout, mode));
            (label.to_string(), state.ui_mode == mode, action)
        }),
    )
}

/// Apply `theme`, `dark`, `layout` and `mode` at once and persist them with the rest of
/// the branding.
fn save_appearance(state: &mut State, theme: &str, dark: bool, layout: &str, mode: &str) {
    state.ui_theme = theme.to_string();
    state.ui_dark = dark;
    state.ui_layout = layout.to_string();
    state.ui_mode = mode.to_string();
    let body = serde_json::json!({
        "server_name": state.server_name.text.trim(),
        "server_slogan": state.server_slogan.text.trim(),
        "login_disclaimer": state.login_disclaimer.text.trim(),
        "ui_theme": theme,
        "ui_appearance": if dark { "dark" } else { "light" },
        "ui_layout": layout,
        "ui_mode": mode,
    })
    .to_string();
    crate::client::spawn_post_json("settings/general", body, |s, resp| {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&resp) {
            if v.get("server_name").is_some() {
                crate::responses::apply_general_settings(s, &resp);
            }
        }
    });
}

/// Server name (reported as Jellyfin's `ServerName`), an optional slogan, and
/// an optional login disclaimer shown on the login screen.
pub fn branding(state: &State, kit: &Kit) -> El {
    let name = TextInput::new(&state.server_name)
        .on_edit(|s: &mut State| &mut s.server_name)
        .label("Server name")
        .placeholder("onerarrt")
        .width(None)
        .build(kit);
    let slogan = TextInput::new(&state.server_slogan)
        .on_edit(|s: &mut State| &mut s.server_slogan)
        .label("Slogan")
        .placeholder("Optional, shown next to the server name")
        .width(None)
        .build(kit);
    let disclaimer = TextInput::new(&state.login_disclaimer)
        .on_edit(|s: &mut State| &mut s.login_disclaimer)
        .label("Login disclaimer")
        .placeholder("Optional, shown on the login screen")
        .width(None)
        .build(kit);
    col()
        .w_full()
        .gap(8.0)
        .child(labelled(kit, "Server name", name))
        .child(labelled(kit, "Slogan", slogan))
        .child(labelled(kit, "Login disclaimer", disclaimer))
        .child(
            row().child(
                Button::new("Save")
                    .variant(ButtonVariant::Submit)
                    .on_press(save_branding)
                    .build(kit),
            ),
        )
}

/// Send all three branding fields together; the server applies them at once.
fn save_branding(state: &mut State) {
    let body = serde_json::json!({
        "server_name": state.server_name.text.trim(),
        "server_slogan": state.server_slogan.text.trim(),
        "login_disclaimer": state.login_disclaimer.text.trim(),
    })
    .to_string();
    state.status = "Saving branding...".to_string();
    crate::client::spawn_post_json(
        "settings/general",
        body,
        |s, resp| match serde_json::from_str::<serde_json::Value>(&resp) {
            Ok(v) if v.get("server_name").is_some() => {
                crate::responses::apply_general_settings(s, &resp);
                s.status = "Branding saved.".to_string();
            }
            Ok(v) => s.status = v["error"].as_str().unwrap_or(&resp).to_string(),
            Err(_) => s.status = resp,
        },
    );
}

/// Whether posters and title searches work, and the TMDB key that turns them on.
pub fn metadata(state: &State, kit: &Kit) -> El {
    if state.caps.tmdb {
        return col()
            .w_full()
            .gap(8.0)
            .child(
                Callout::success()
                    .title("TMDB is connected")
                    .description("Posters, title matching and the Request search are on.")
                    .build(kit),
            )
            .child(
                row().child(
                    Button::new("Remove saved key")
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(|s: &mut State| save_key(s, String::new()))
                        .build(kit),
                ),
            );
    }
    let input = TextInput::new(&state.tmdb_key)
        .on_edit(|s: &mut State| &mut s.tmdb_key)
        .label("TMDB API key")
        .placeholder("API key or read access token")
        .secure()
        .width(None)
        .build(kit);
    col()
        .w_full()
        .gap(8.0)
        .child(
            Callout::warning()
                .title("TMDB is not connected")
                .description(
                    "Without it there are no posters and no titles to request. Get a free API key \
                     at themoviedb.org/settings/api and paste it here.",
                )
                .build(kit),
        )
        .child(labelled(kit, "TMDB API key", input))
        .child(
            row().child(
                Button::new("Connect")
                    .variant(ButtonVariant::Submit)
                    .on_press(|s: &mut State| {
                        let key = s.tmdb_key.text.trim().to_string();
                        if key.is_empty() {
                            s.status = "Paste a TMDB API key first.".to_string();
                        } else {
                            save_key(s, key);
                        }
                    })
                    .build(kit),
            ),
        )
}

/// Send the key to the server, which checks it with TMDB before keeping it. An empty
/// key removes the saved one and falls back to config.toml.
fn save_key(state: &mut State, key: String) {
    state.status = "Checking the key with TMDB...".to_string();
    let body = serde_json::json!({ "tmdb_api_key": key }).to_string();
    crate::client::spawn_post_json(
        "settings/metadata",
        body,
        |s, resp| match serde_json::from_str::<serde_json::Value>(&resp) {
            Ok(v) if v.get("tmdb_configured").is_some() => {
                s.caps.tmdb = v["tmdb_configured"].as_bool().unwrap_or(false);
                s.tmdb_key = rune::TextEdit::new("");
                s.status = if s.caps.tmdb {
                    "TMDB is connected.".to_string()
                } else {
                    "Saved key removed.".to_string()
                };
            }
            Ok(v) => s.status = v["error"].as_str().unwrap_or(&resp).to_string(),
            Err(_) => s.status = resp,
        },
    );
}
