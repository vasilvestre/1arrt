use super::{ChipAction, chips, group, labelled};
use crate::State;
use crate::i18n::Lang;
use rune::{El, col, row, text};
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
        page = page
            .child(group(kit, "Metadata", "").child(metadata(state, kit)))
            .child(
                group(
                    kit,
                    "Subtitles",
                    "Where subtitle searches look. Gestdown needs no key.",
                )
                .child(subtitle_providers(state, kit)),
            );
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
    .child(
        group(
            kit,
            "Updates",
            "Check the published GitHub releases and install a newer build in place. \
             The server restarts after installing.",
        )
        .child(updates(state, kit)),
    )
}

/// Update channel and the last GitHub release check, with an in-place install button.
fn updates(state: &State, kit: &Kit) -> El {
    let mut column = col().w_full().gap(12.0).child(chips(
        kit,
        "Channel",
        [("Stable", "stable"), ("Dev", "dev")].map(|(label, channel)| {
            let action: ChipAction = Box::new(move |s: &mut State| {
                s.update_channel = channel.to_string();
                s.update_info = None;
                s.status.clear();
            });
            (label.to_string(), state.update_channel == channel, action)
        }),
    ));
    if let Some(info) = &state.update_info {
        let available = info["available"].as_bool().unwrap_or(false);
        let message = info["message"].as_str();
        let tag = info["latest_tag"].as_str();
        let published = info["published_at"]
            .as_str()
            .map(|date| date.get(..10).unwrap_or(date));
        let variant = info["variant"].as_str().unwrap_or("media");
        let current = info["current_version"].as_str().unwrap_or("?");
        let commit = info["current_commit"]
            .as_str()
            .filter(|commit| !commit.is_empty())
            .map(|commit| commit.get(..7).unwrap_or(commit));
        let warning = available
            || message.is_some_and(|message| {
                message.starts_with("No ")
                    || message.starts_with("Release ")
                    || message.starts_with("A new release")
            });
        let title = if available {
            format!("Update available: {}", tag.unwrap_or("new release"))
        } else {
            message
                .map(str::to_string)
                .unwrap_or_else(|| format!("onerarrt {current} is up to date."))
        };
        let mut description = format!("{variant} build");
        if available {
            description.push_str(&format!(
                " for {} published {}",
                info["target"].as_str().unwrap_or("this platform"),
                published.unwrap_or("at an unknown date")
            ));
        } else if let Some(commit) = commit {
            description.push_str(&format!(" · current commit {commit}"));
        }
        let callout = if warning {
            Callout::warning()
        } else {
            Callout::success()
        };
        column = column.child(callout.title(title).description(description).build(kit));
        if available && info["install_supported"].as_bool().unwrap_or(false) {
            let label = format!("Install {} and restart", tag.unwrap_or("update"));
            column = column.child(
                row().child(
                    Button::new(label)
                        .variant(ButtonVariant::Submit)
                        .on_press(|s: &mut State| install_update(s))
                        .build(kit),
                ),
            );
        }
    }
    let check_label = if state.update_busy {
        "Checking..."
    } else {
        "Check for updates"
    };
    column.child(
        row().child(
            Button::new(check_label)
                .variant(if state.update_busy {
                    ButtonVariant::Loading
                } else {
                    ButtonVariant::Outline
                })
                .on_press(|s: &mut State| check_update(s))
                .build(kit),
        ),
    )
}

fn check_update(state: &mut State) {
    if state.update_busy {
        return;
    }
    let channel = state.update_channel.clone();
    state.update_busy = true;
    state.status = "Checking GitHub releases...".to_string();
    crate::client::spawn_get(&format!("update?channel={channel}"), |s, resp| {
        s.update_busy = false;
        match serde_json::from_str::<serde_json::Value>(&resp) {
            Ok(v) if v.get("current_version").is_some() => {
                s.update_info = Some(v);
                s.status.clear();
            }
            Ok(v) => s.status = v["error"].as_str().unwrap_or(&resp).to_string(),
            Err(_) if resp.is_empty() => s.status = "No answer from the server.".to_string(),
            Err(_) => s.status = resp,
        }
    });
}

fn install_update(state: &mut State) {
    if state.update_busy {
        return;
    }
    let channel = state.update_channel.clone();
    state.update_busy = true;
    state.status = "Downloading and installing the update...".to_string();
    let body = serde_json::json!({ "channel": channel }).to_string();
    crate::client::spawn_post_json("update/install", body, |s, resp| {
        s.update_busy = false;
        match serde_json::from_str::<serde_json::Value>(&resp) {
            Ok(v) if v.get("ok").is_some() => {
                s.update_info = None;
                s.status =
                    "Update installed. The server restarts now; reload when it answers again."
                        .to_string();
            }
            Ok(v) => s.status = v["error"].as_str().unwrap_or(&resp).to_string(),
            Err(_) if resp.is_empty() => {
                s.status = "The server restarted. Reload when it answers again.".to_string();
            }
            Err(_) => s.status = resp,
        }
    });
}

pub fn language(state: &State, kit: &Kit) -> El {
    chips(
        kit,
        "Language",
        [Lang::En, Lang::Fr, Lang::Es, Lang::De].map(|lang| {
            let (theme, dark, layout, mode) = (
                state.ui_theme.clone(),
                state.ui_dark,
                state.ui_layout.clone(),
                state.ui_mode.clone(),
            );
            let action: ChipAction = Box::new(move |s: &mut State| {
                s.lang = lang;
                // Stored with the branding so the language survives a reload and the
                // server lists titles and synopses in it too.
                save_appearance(s, &theme, dark, &layout, &mode);
            });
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
        "ui_language": state.lang.code(),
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

/// Whether posters and title searches work, the keys that turn them on, and which
/// provider (TMDB or TVDB) matches anime.
pub fn metadata(state: &State, kit: &Kit) -> El {
    let mut page = col().w_full().gap(16.0).child(provider_status(
        kit,
        "TMDB",
        state.caps.tmdb,
        &state.tmdb_key,
        |s: &mut State| &mut s.tmdb_key,
        state.tmdb_read_only,
        "Without it there are no posters and no titles to request. Get a free API key \
         at themoviedb.org/settings/api and paste it here.",
        |s: &mut State, key: String| save_key(s, "tmdb_api_key", key),
    ));
    page = page.child(provider_status(
        kit,
        "TVDB",
        state.caps.tvdb,
        &state.tvdb_key,
        |s: &mut State| &mut s.tvdb_key,
        state.tvdb_read_only,
        "Optional: a second provider, picked per kind below (anime, say) instead of TMDB. \
         Get a free v4 API key at thetvdb.com/api-information.",
        |s: &mut State, key: String| save_key(s, "tvdb_api_key", key),
    ));
    if state.caps.tmdb && state.caps.tvdb {
        page = page.child(anime_source_picker(state, kit));
    }
    page
}

/// Subtitle providers that need a key: Subdl and OpenSubtitles. Gestdown needs none.
pub fn subtitle_providers(state: &State, kit: &Kit) -> El {
    col()
        .w_full()
        .gap(16.0)
        .child(provider_status(
            kit,
            "Subdl",
            state.subdl_configured,
            &state.subdl_key,
            |s: &mut State| &mut s.subdl_key,
            false,
            "Subdl answers films and series with no account needed beyond its key. \
             Get one free at subdl.com.",
            |s: &mut State, key: String| save_key(s, "subdl_api_key", key),
        ))
        .child(provider_status(
            kit,
            "OpenSubtitles",
            state.opensubtitles_configured,
            &state.opensubtitles_key,
            |s: &mut State| &mut s.opensubtitles_key,
            false,
            "Optional: the largest catalogue. OpenSubtitles.com gives a free API key \
             with a small daily download limit.",
            |s: &mut State, key: String| save_key(s, "opensubtitles_api_key", key),
        ))
}

/// One provider's connected state, or a key field to connect it.
#[allow(clippy::too_many_arguments)]
fn provider_status(
    kit: &Kit,
    name: &'static str,
    connected: bool,
    key_field: &rune::TextEdit,
    on_edit: fn(&mut State) -> &mut rune::TextEdit,
    locked: bool,
    disconnected_hint: &str,
    on_save: fn(&mut State, String),
) -> El {
    if connected {
        let header = col().w_full().gap(8.0).child(
            Callout::success()
                .title(format!("{name} is connected"))
                .build(kit),
        );
        if locked {
            return header.child(
                text(
                    "This deployment sets the key in its environment. \
                     Change ONERARRT_TMDB_API_KEY to use another one."
                        .to_string(),
                )
                .font(kit.ty.small)
                .color(kit.c.text_muted),
            );
        }
        return header.child(
            row().child(
                Button::new("Remove saved key")
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut State| on_save(s, String::new()))
                    .build(kit),
            ),
        );
    }
    let input = TextInput::new(key_field)
        .on_edit(on_edit)
        .label(format!("{name} API key"))
        .placeholder("API key or read access token")
        .secure()
        .width(None)
        .build(kit);
    col()
        .w_full()
        .gap(8.0)
        .child(
            Callout::warning()
                .title(format!("{name} is not connected"))
                .description(disconnected_hint)
                .build(kit),
        )
        .child(labelled(kit, &format!("{name} API key"), input))
        .child(
            row().child(
                Button::new("Connect")
                    .variant(ButtonVariant::Submit)
                    .on_press(move |s: &mut State| {
                        let key = on_edit(s).text.trim().to_string();
                        if key.is_empty() {
                            s.status = format!("Paste a {name} API key first.");
                        } else {
                            on_save(s, key);
                        }
                    })
                    .build(kit),
            ),
        )
}

/// Which connected provider matches anime: TMDB (the default) or TVDB.
fn anime_source_picker(state: &State, kit: &Kit) -> El {
    chips(
        kit,
        "Anime metadata",
        [("TMDB", "tmdb"), ("TVDB", "tvdb")].map(|(label, source)| {
            let action: ChipAction = Box::new(move |s: &mut State| {
                s.anime_metadata_source = source.to_string();
                let body = serde_json::json!({ "anime_metadata_source": source }).to_string();
                crate::client::spawn_post_json("settings/metadata", body, |_, _| {});
            });
            (
                label.to_string(),
                state.anime_metadata_source == source,
                action,
            )
        }),
    )
}

/// Send one key to the server, which checks it with its provider before keeping it. An
/// empty key removes the saved one (TMDB falls back to config.toml; TVDB simply turns off).
fn save_key(state: &mut State, field: &'static str, key: String) {
    state.status = "Checking the key...".to_string();
    let body = serde_json::json!({ field: key }).to_string();
    crate::client::spawn_post_json(
        "settings/metadata",
        body,
        |s, resp| match serde_json::from_str::<serde_json::Value>(&resp) {
            Ok(v) if v.get("tmdb_configured").is_some() => {
                s.caps.tmdb = v["tmdb_configured"].as_bool().unwrap_or(false);
                s.caps.tvdb = v["tvdb_configured"].as_bool().unwrap_or(false);
                s.subdl_configured = v["subdl_configured"].as_bool().unwrap_or(false);
                s.opensubtitles_configured =
                    v["opensubtitles_configured"].as_bool().unwrap_or(false);
                s.tmdb_key = rune::TextEdit::new("");
                s.tvdb_key = rune::TextEdit::new("");
                s.subdl_key = rune::TextEdit::new("");
                s.opensubtitles_key = rune::TextEdit::new("");
                s.status = "Saved.".to_string();
            }
            Ok(v) => s.status = v["error"].as_str().unwrap_or(&resp).to_string(),
            Err(_) => s.status = resp,
        },
    );
}
