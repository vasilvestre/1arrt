use crate::icons;
use crate::{PlaybackState, State, format_time};
use rune::{Color, Cx, El, Player, PlayerState, SurfaceFit, col, el, row, text};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit,
    Menu, MenuEntry, MenuItem, Placement, Slider, TextInput, root,
};

const RATES: [f32; 5] = [0.5, 1.0, 1.25, 1.5, 2.0];
const QUALITIES: [&str; 6] = ["auto", "source", "1080p", "720p", "480p", "360p"];
const SPEEDS: [&str; 3] = ["fast", "balanced", "quality"];

/// Start playback for one item; the player opens over the current page. A started
/// item resumes; a watched one starts over.
pub fn open(state: &mut State, item_id: String) {
    let watched = state
        .library
        .iter()
        .any(|item| item.id == item_id && item.watched);
    open_at(state, item_id, watched);
}

/// Start playback from the beginning, ignoring the saved position.
pub fn open_from_start(state: &mut State, item_id: String) {
    open_at(state, item_id, true);
}

fn open_at(state: &mut State, item_id: String, from_start: bool) {
    let Some(item) = state
        .library
        .iter()
        .find(|candidate| candidate.id == item_id)
        .cloned()
    else {
        return;
    };
    let quality = if state.playback.quality.is_empty() {
        state.player_settings.quality.clone()
    } else {
        state.playback.quality.clone()
    };
    let speed = if state.playback.speed.is_empty() {
        state.player_settings.speed.clone()
    } else {
        state.playback.speed.clone()
    };
    drop_player(state);
    state.playback = PlaybackState {
        item_id: Some(item.id.clone()),
        title: item.series_name().unwrap_or_else(|| item.title.clone()),
        subtitle: if item.is_episode() {
            item.episode_label()
        } else {
            item.caption()
        },
        replay: from_start,
        mode: "auto".to_string(),
        quality,
        speed,
        volume: state.player_settings.volume,
        muted: true,
        rate: 1.0,
        loading: true,
        ..Default::default()
    };
    load(state);
}

/// Fetch playback info for the selected item and rebuild the player.
pub fn load(state: &mut State) {
    let Some(id) = state.playback.item_id.clone() else {
        return;
    };
    let quality = state.playback.quality.clone();
    let speed = state.playback.speed.clone();
    let start = state.playback.start_hint;
    state.playback.loading = true;
    state.playback.error = None;
    let resume = !state.playback.replay
        && start <= 0.5
        && state.player_settings.resume_behavior != "start_over";
    let burn = if state.playback.burn_subtitle {
        state.playback.subtitle_track
    } else {
        None
    };
    let client: serde_json::Value = serde_json::from_str(&crate::hls::client_capabilities())
        .unwrap_or_else(
            |_| serde_json::json!({"mp4": true, "h264": true, "aac": true, "hdr": false}),
        );
    let body = serde_json::json!({
        "quality": quality,
        "speed": speed,
        "start_seconds": start,
        "mode": "auto",
        "resume": resume,
        "audio_track": state.playback.audio_track,
        "subtitle_track": burn,
        "client": client,
    })
    .to_string();
    crate::client::spawn_post_json(
        &format!("items/{id}/playback-session"),
        body,
        |state, body| apply_info(state, &body),
    );
}

fn apply_info(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        state.playback.loading = false;
        state.playback.error = Some("playback info failed".to_string());
        return;
    };
    if let Some(error) = value["error"].as_str() {
        state.playback.loading = false;
        state.playback.error = Some(error.to_string());
        return;
    }
    state.playback.mode = value["mode"].as_str().unwrap_or("direct").to_string();
    state.playback.quality = value["quality"].as_str().unwrap_or("auto").to_string();
    state.playback.speed = value["speed"].as_str().unwrap_or("balanced").to_string();
    state.playback.container = value["container"].as_str().unwrap_or("").to_string();
    state.playback.video_codec = value["video_codec"].as_str().unwrap_or("").to_string();
    state.playback.direct_capable = value["direct_capable"].as_bool().unwrap_or(false);
    state.playback.duration = value["duration_seconds"].as_f64().unwrap_or(0.0);
    state.playback.session_id = value["session_id"].as_str().map(str::to_string);
    state.playback.base = value["start_seconds"]
        .as_f64()
        .or_else(|| value["base_seconds"].as_f64())
        .unwrap_or(0.0);
    state.playback.buffered =
        state.playback.base + value["encoded_seconds"].as_f64().unwrap_or(0.0);
    state.playback.client_buffered = 0.0;
    state.playback.status_tick = 0.0;
    state.playback.resume_seconds = value["resume_seconds"].as_f64().unwrap_or(0.0);
    // The server starts a little before the requested target so the first frame has a
    // running start. Keep the requested position and seek into the session by the difference.
    let requested = state.playback.start_hint.max(state.playback.base);
    state.playback.position = requested;
    state.playback.next_tick = 0.0;
    state.playback.stream_url = value["stream_url"].as_str().map(str::to_string);
    state.playback.hls_url = value["playlist_url"]
        .as_str()
        .or_else(|| value["hls_url"].as_str())
        .map(str::to_string);
    state.status = format!("{} / {}", state.playback.mode, state.playback.quality);
    build_player(state);
    load_queue(state);
    load_tracks(state);
}

fn load_tracks(state: &mut State) {
    let Some(id) = state.playback.item_id.clone() else {
        return;
    };
    crate::client::spawn_get(&format!("items/{id}/tracks"), |state, body| {
        apply_tracks(state, &body)
    });
}

fn track_choice(value: &serde_json::Value, kind: &str) -> Option<crate::TrackChoice> {
    let index = value["index"].as_u64().map(|index| index as u32);
    let sidecar = value["id"].as_i64();
    let language = value["language"].as_str().unwrap_or("und");
    let title = value["title"].as_str().unwrap_or_default();
    let label = if title.is_empty() {
        format!("{language} ({})", value["codec"].as_str().unwrap_or(kind))
    } else {
        format!("{language} · {title}")
    };
    Some(crate::TrackChoice {
        index,
        sidecar,
        label,
        image: value["image"].as_bool().unwrap_or(false),
        url: value["url"].as_str().map(str::to_string),
    })
}

fn apply_tracks(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    state.playback.audio_tracks = value["audio"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|track| track_choice(track, "audio"))
        .collect();
    state.playback.subtitle_tracks = value["subtitles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|track| track_choice(track, "subtitle"))
        .collect();
    // Keep a text subtitle attached when the track list arrives after the first mount.
    if let Some(url) = state.playback.subtitle_url.clone() {
        crate::hls::load_subtitles(&url);
    }
}

/// Switch the audio stream without losing the playhead. The server restarts its
/// transcode a few seconds before the current position, so the client seeks back to it.
fn select_audio(state: &mut State, index: u32) {
    if state.playback.audio_track == Some(index) {
        return;
    }
    state.playback.audio_track = Some(index);
    state.playback.start_hint = state.playback.position;
    state.playback.loading = true;
    load(state);
}

/// Attach a text subtitle as a WebVTT track, or restart the transcode to burn an
/// image subtitle in.
fn select_subtitle(state: &mut State, choice: &crate::TrackChoice) {
    // A session that burned subtitles in cannot show different text without a restart.
    let was_burning = state.playback.burn_subtitle;
    state.playback.subtitle_sidecar = choice.sidecar;
    state.playback.subtitle_track = choice.index;
    state.playback.burn_subtitle = choice.image;
    state.playback.subtitle_url = if choice.image {
        None
    } else {
        choice.url.clone()
    };
    crate::hls::load_subtitles(state.playback.subtitle_url.as_deref().unwrap_or(""));
    if choice.image || was_burning {
        state.playback.start_hint = state.playback.position;
        state.playback.loading = true;
        load(state);
    }
}

fn clear_subtitle(state: &mut State) {
    let was_burning = state.playback.burn_subtitle;
    state.playback.subtitle_sidecar = None;
    state.playback.subtitle_track = None;
    state.playback.burn_subtitle = false;
    state.playback.subtitle_url = None;
    crate::hls::load_subtitles("");
    if was_burning {
        state.playback.start_hint = state.playback.position;
        state.playback.loading = true;
        load(state);
    }
}

fn load_queue(state: &mut State) {
    let Some(id) = state.playback.item_id.clone() else {
        return;
    };
    crate::client::spawn_get(&format!("items/{id}/play-queue"), |state, body| {
        apply_queue(state, &body)
    });
}

fn episode_from(value: &serde_json::Value) -> Option<crate::QueueEpisode> {
    Some(crate::QueueEpisode {
        id: value["id"].as_str()?.to_string(),
        title: value["title"].as_str().unwrap_or_default().to_string(),
        season: value["season"].as_i64().unwrap_or(0),
        episode: value["episode"].as_i64().unwrap_or(0),
        resume_seconds: value["resume_seconds"].as_f64().unwrap_or(0.0),
        watched: value["watched"].as_bool().unwrap_or(false),
    })
}

fn apply_queue(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    state.playback.next_episode = episode_from(&value["next"]);
    state.playback.previous_episode = episode_from(&value["previous"]);
    state.playback.queue = value["queue"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(episode_from)
        .collect();
}

/// Start a queue episode, using its own saved resume point.
pub fn open_episode(state: &mut State, episode: &crate::QueueEpisode) {
    save(state);
    drop_player(state);
    let resume = episode.resume_seconds.max(0.0);
    // Binge-watching keeps what the viewer set: sound, speed and stream settings.
    let previous = std::mem::take(&mut state.playback);
    state.playback = PlaybackState {
        item_id: Some(episode.id.clone()),
        title: episode.title.clone(),
        subtitle: format!("S{} E{}", episode.season, episode.episode),
        mode: "auto".to_string(),
        quality: previous.quality,
        speed: previous.speed,
        volume: previous.volume,
        muted: previous.muted,
        rate: previous.rate,
        start_hint: resume,
        replay: resume <= 0.5,
        loading: true,
        ..Default::default()
    };
    load(state);
}

fn build_player(state: &mut State) {
    let Some(url) = state.playback.target_url().map(str::to_string) else {
        state.playback.error = Some("no stream URL returned".to_string());
        return;
    };
    // A new session reuses the same quality URL. A nonce keeps Chrome's media cache from
    // replaying a playlist whose segments belonged to the previous transcode.
    let nonce = state.client.next_seq();
    let url = if url.contains('?') {
        format!("{url}&_={nonce}")
    } else {
        format!("{url}?_={nonce}")
    };
    let volume = if state.playback.volume > 0.0 {
        state.playback.volume
    } else {
        0.8
    };
    let muted = if state.playback.volume > 0.0 {
        state.playback.muted
    } else {
        true
    };
    let rate = if state.playback.rate > 0.0 {
        state.playback.rate
    } else {
        1.0
    };
    drop_player(state);
    let source = if state.playback.mode == "direct" {
        url
    } else {
        let source = crate::hls::create_hls_source(&url, state.playback.duration);
        state.playback.hls_source = Some(source.clone());
        source
    };
    let player = rune::Player::url(source);
    // Browsers only autoplay muted media without a gesture; the controls unmute.
    player.set_volume(volume as f32);
    player.set_muted(muted);
    player.set_rate(rate as f32);
    state.playback.volume = volume;
    state.playback.muted = muted;
    state.playback.rate = rate;
    state.playback.position = state.playback.position.max(state.playback.base);
    let offset = state.playback.position - state.playback.base;
    if offset > 0.5 {
        player.seek(offset);
    }
    player.play();
    state.playback.player = Some(player);
    state.playback.next_tick = 0.0;
    state.playback.loading = true;
    crate::hls::set_media_session(&state.playback.title);
    if let Some(url) = state.playback.subtitle_url.clone() {
        crate::hls::load_subtitles(&url);
    }
}

/// Pause and release the player and the MediaSource feeding it.
pub fn drop_player(state: &mut State) {
    if let Some(player) = state.playback.player.take() {
        player.pause();
    }
    if let Some(source) = state.playback.hls_source.take() {
        crate::hls::dispose_hls_source(&source);
    }
}

/// Save the current position and stop the local player plus its transcode.
fn stop(state: &mut State) {
    // Resume points and watched flags change while playing: refresh the shelves once
    // the server has the final position.
    save_then(state, |_, _| crate::reload_library());
    drop_player(state);
    if let Some(session) = state.playback.session_id.take() {
        crate::client::spawn_post_json(&format!("playback/{session}/stop"), "{}".into(), |_, _| {});
    } else if let Some(id) = state.playback.item_id.clone() {
        crate::client::spawn_post_json(
            &format!("items/{id}/transcode/stop"),
            "{}".into(),
            |_, _| {},
        );
    }
}

/// Persist the current position. A position near the end marks the item watched.
pub fn save(state: &mut State) {
    save_then(state, |_, _| {});
}

/// Persist the current position, then run `done` once the server has it (at once when
/// there is nothing to save).
fn save_then(state: &mut State, done: impl FnOnce(&mut State, String) + Send + 'static) {
    let Some(id) = state.playback.item_id.clone() else {
        return done(state, String::new());
    };
    let position = state.playback.position;
    if position < 1.0 {
        return done(state, String::new());
    }
    let watched = state.playback.duration > 0.0 && position >= state.playback.duration - 5.0;
    let body = serde_json::json!({
        "position_seconds": position,
        "watched": watched,
    })
    .to_string();
    crate::client::spawn_post_json(&format!("items/{id}/playback"), body, done);
}

/// Seek within the current transcode when the target is already encoded, otherwise restart
/// the transcode at the target. Direct play seeks the original file.
pub fn seek_to(state: &mut State, target: f64) {
    let target = target.clamp(0.0, state.playback.duration.max(0.0));
    if state.playback.mode == "direct" {
        if let Some(player) = &state.playback.player {
            player.seek(target);
        }
        state.playback.position = target;
        return;
    }
    let base = state.playback.base;
    let encoded_end = state.playback.buffered.max(base);
    if target >= base && target <= encoded_end {
        if let Some(player) = &state.playback.player {
            player.seek(target - base);
        }
        state.playback.position = target;
    } else {
        state.playback.start_hint = target;
        state.playback.position = target;
        state.playback.loading = true;
        load(state);
    }
}

/// Stop playback and close the player, back to the page it was opened from.
pub fn close(state: &mut State) {
    stop(state);
    state.playback = PlaybackState::default();
}

/// Play or pause; with no stream attached yet, start one.
pub fn toggle(state: &mut State) {
    if let Some(player) = state.playback.player.clone() {
        if player.is_playing() {
            player.pause();
            save(state);
        } else {
            player.play();
        }
    } else {
        load(state);
    }
}

pub fn replay(state: &mut State) {
    save(state);
    drop_player(state);
    state.playback.ended = false;
    state.playback.start_hint = 0.0;
    state.playback.position = 0.0;
    state.playback.replay = true;
    state.playback.countdown_until = 0.0;
    state.playback.countdown_seconds = 0.0;
    state.playback.loading = true;
    load(state);
}

fn end_card(state: &State, kit: &Kit) -> El {
    let next = state.playback.next_episode.clone();
    let mut buttons = row().gap(8.0).items_center();
    if let Some(next) = next.clone() {
        buttons = buttons.child(
            Button::new("Play next")
                .variant(ButtonVariant::Submit)
                .on_press(move |state: &mut State| open_episode(state, &next))
                .build(kit),
        );
    }
    if state.playback.countdown_seconds > 0.0 {
        buttons = buttons.child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .on_press(|state: &mut State| {
                    state.playback.countdown_until = 0.0;
                    state.playback.countdown_seconds = 0.0;
                })
                .build(kit),
        );
    }
    buttons = buttons
        .child(
            Button::new("Replay")
                .variant(ButtonVariant::Outline)
                .on_press(|state: &mut State| replay(state))
                .build(kit),
        )
        .child(
            Button::new("Close")
                .variant(ButtonVariant::GhostMuted)
                .on_press(close)
                .build(kit),
        );
    let countdown = if state.playback.countdown_seconds > 0.0 {
        format!(
            "Next episode in {:.0}s",
            state.playback.countdown_seconds.ceil()
        )
    } else {
        String::new()
    };
    col()
        .items_center()
        .gap(8.0)
        .child(
            text("Playback finished".to_string())
                .font(kit.ty.ui_medium)
                .color(kit.c.text_base),
        )
        .child(
            text(
                next.map(|episode| episode.label())
                    .unwrap_or_else(|| "No next episode".to_string()),
            )
            .font(kit.ty.small)
            .color(kit.c.text_muted),
        )
        .child(text(countdown).font(kit.ty.small).color(kit.c.text_faint))
        .child(buttons)
}

fn queue_panel(state: &State, kit: &Kit) -> El {
    let mut list = col()
        .w_full()
        .gap(4.0)
        .px(16.0)
        .py(12.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(
            text("Play queue".to_string())
                .font(kit.ty.ui_medium)
                .color(kit.c.text_base),
        );
    if state.playback.queue.is_empty() {
        list = list.child(
            text("No episodes in this queue".to_string())
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );
    }
    for episode in &state.playback.queue {
        let episode = episode.clone();
        let active = state.playback.item_id.as_deref() == Some(episode.id.as_str());
        list = list.child(
            Button::new(episode.label())
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .on_press(move |state: &mut State| open_episode(state, &episode))
                .build(kit),
        );
    }
    list
}

fn tracks_panel(state: &State, kit: &Kit) -> El {
    let mut panel = col()
        .w_full()
        .gap(4.0)
        .px(16.0)
        .py(12.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(
            text("Audio".to_string())
                .font(kit.ty.ui_medium)
                .color(kit.c.text_base),
        );
    if state.playback.audio_tracks.is_empty() {
        panel = panel.child(
            text("No audio tracks".to_string())
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );
    }
    for track in &state.playback.audio_tracks {
        let track = track.clone();
        let index = track.index.unwrap_or(0);
        let active = state.playback.audio_track == track.index;
        panel = panel.child(
            Button::new(track.label)
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .on_press(move |state: &mut State| select_audio(state, index))
                .build(kit),
        );
    }
    panel = panel.child(
        text("Subtitles".to_string())
            .font(kit.ty.ui_medium)
            .color(kit.c.text_base),
    );
    let off = state.playback.subtitle_track.is_none() && state.playback.subtitle_sidecar.is_none();
    panel = panel.child(
        Button::new("Off")
            .variant(if off {
                ButtonVariant::Contrast
            } else {
                ButtonVariant::Ghost
            })
            .on_press(|state: &mut State| clear_subtitle(state))
            .build(kit),
    );
    for track in &state.playback.subtitle_tracks {
        let track = track.clone();
        let active = match track.sidecar {
            Some(sidecar) => state.playback.subtitle_sidecar == Some(sidecar),
            None => state.playback.subtitle_track == track.index,
        };
        let label = if track.image {
            format!("{} · burn in", track.label)
        } else {
            track.label.clone()
        };
        panel = panel.child(
            Button::new(label)
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .on_press(move |state: &mut State| select_subtitle(state, &track))
                .build(kit),
        );
    }
    panel
}

fn settings_panel(state: &State, kit: &Kit) -> El {
    let quality = chips(
        kit,
        "Default quality",
        QUALITIES.iter().map(|quality| {
            let quality = quality.to_string();
            (
                quality.clone(),
                state.player_settings.quality == quality,
                Box::new(move |state: &mut State| {
                    state.player_settings.quality = quality.clone();
                    save_player_settings(state);
                }) as Box<dyn Fn(&mut State)>,
            )
        }),
    );
    let speed = chips(
        kit,
        "Default speed",
        SPEEDS.iter().map(|speed| {
            let speed = speed.to_string();
            (
                speed.clone(),
                state.player_settings.speed == speed,
                Box::new(move |state: &mut State| {
                    state.player_settings.speed = speed.clone();
                    save_player_settings(state);
                }) as Box<dyn Fn(&mut State)>,
            )
        }),
    );
    let resume = chips(
        kit,
        "Resume",
        [
            ("ask", "Ask"),
            ("resume", "Resume"),
            ("start_over", "Start over"),
        ]
        .into_iter()
        .map(|(value, label)| {
            let value = value.to_string();
            (
                label.to_string(),
                state.player_settings.resume_behavior == value,
                Box::new(move |state: &mut State| {
                    state.player_settings.resume_behavior = value.clone();
                    save_player_settings(state);
                }) as Box<dyn Fn(&mut State)>,
            )
        }),
    );
    let autoplay = chips(
        kit,
        "Autoplay next",
        [(true, "On"), (false, "Off")]
            .into_iter()
            .map(|(value, label)| {
                (
                    label.to_string(),
                    state.player_settings.autoplay_next == value,
                    Box::new(move |state: &mut State| {
                        state.player_settings.autoplay_next = value;
                        save_player_settings(state);
                    }) as Box<dyn Fn(&mut State)>,
                )
            }),
    );
    let controls = chips(
        kit,
        "Controls",
        [(true, "Auto-hide"), (false, "Always show")]
            .into_iter()
            .map(|(value, label)| {
                (
                    label.to_string(),
                    state.player_settings.auto_hide == value,
                    Box::new(move |state: &mut State| {
                        state.player_settings.auto_hide = value;
                        save_player_settings(state);
                    }) as Box<dyn Fn(&mut State)>,
                )
            }),
    );
    let volume = Slider::new("settings-volume", state.player_settings.volume as f32)
        .range(0.0..=1.0)
        .width(180.0)
        .label("Default volume")
        .on_change(|state: &mut State, value, _done| {
            state.player_settings.volume = f64::from(value);
            save_player_settings(state);
        })
        .build(kit);
    let audio = TextInput::new(&state.player_audio_language)
        .on_edit(|state: &mut State| &mut state.player_audio_language)
        .label("Audio language")
        .placeholder("for example en")
        .width(None)
        .build(kit);
    let subtitle = TextInput::new(&state.player_subtitle_language)
        .on_edit(|state: &mut State| &mut state.player_subtitle_language)
        .label("Subtitle language")
        .placeholder("for example fr")
        .width(None)
        .build(kit);
    let actions = row()
        .gap(8.0)
        .items_center()
        .child(
            Button::new("Save")
                .variant(ButtonVariant::Submit)
                .on_press(|state: &mut State| save_player_settings(state))
                .build(kit),
        )
        .child(
            Button::new("Close")
                .variant(ButtonVariant::Ghost)
                .on_press(|state: &mut State| state.playback.settings_open = false)
                .build(kit),
        );
    col()
        .w_full()
        .gap(8.0)
        .px(16.0)
        .py(12.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(
            text("Player settings".to_string())
                .font(kit.ty.ui_medium)
                .color(kit.c.text_base),
        )
        .child(quality)
        .child(speed)
        .child(resume)
        .child(autoplay)
        .child(controls)
        .child(volume)
        .child(audio)
        .child(subtitle)
        .child(actions)
}

fn save_player_settings(state: &mut State) {
    state.player_settings.audio_language = state.player_audio_language.text.clone();
    state.player_settings.subtitle_language = state.player_subtitle_language.text.clone();
    let body = serde_json::json!({
        "user": "default",
        "quality": state.player_settings.quality,
        "speed": state.player_settings.speed,
        "resume_behavior": state.player_settings.resume_behavior,
        "autoplay_next": state.player_settings.autoplay_next,
        "volume": state.player_settings.volume,
        "auto_hide": state.player_settings.auto_hide,
        "audio_language": state.player_settings.audio_language,
        "subtitle_language": state.player_settings.subtitle_language,
    })
    .to_string();
    crate::client::spawn_post_json("player-settings", body, |state, response| {
        if !response.contains("error") {
            state.status = "Player settings saved".to_string();
        }
    });
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let mut layer = Vec::new();

    let player = state.playback.player.as_ref();
    // Do not hand the surface to the renderer until the browser has a decoded frame. Importing
    // a video element before its first frame throws inside wgpu on WebGPU.
    let showing = player.filter(|_| !state.playback.loading);
    let playing = player.is_some_and(Player::is_playing);
    let mode_badge = match state.playback.mode.as_str() {
        "direct" => Badge::new("Direct play")
            .variant(BadgeVariant::Accent)
            .build(kit),
        "transcode" => Badge::new("HLS transcode")
            .variant(BadgeVariant::Subtle)
            .build(kit),
        _ => Badge::new("Auto").variant(BadgeVariant::Subtle).build(kit),
    };
    let title_bar = row()
        .w_full()
        .justify_between()
        .items_center()
        .px(8.0)
        .py(8.0)
        .child(
            row()
                .gap(8.0)
                .items_center()
                .child(
                    IconButton::new(&icons::BACK)
                        .variant(IconButtonVariant::Ghost)
                        .control_size(ControlSize::Large)
                        .label("Close player")
                        .on_press(close)
                        .build(kit),
                )
                .child(
                    col()
                        .gap(2.0)
                        .child(
                            text(state.playback.title.clone())
                                .font(kit.ty.ui_medium)
                                .color(kit.c.text_base),
                        )
                        .child(
                            text(state.playback.subtitle.clone())
                                .font(kit.ty.small)
                                .color(kit.c.text_muted),
                        ),
                ),
        )
        .child(
            row()
                .gap(8.0)
                .child(mode_badge)
                .child(
                    Badge::new(state.playback.quality.to_uppercase())
                        .variant(BadgeVariant::Subtle)
                        .build(kit),
                )
                .child(
                    Badge::new(state.playback.speed.clone())
                        .variant(BadgeVariant::Subtle)
                        .build(kit),
                )
                .child(
                    Button::new("Queue")
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(|state: &mut State| {
                            state.playback.queue_open = !state.playback.queue_open;
                        })
                        .build(kit),
                )
                .child(
                    Button::new("Tracks")
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(|state: &mut State| {
                            state.playback.tracks_open = !state.playback.tracks_open;
                        })
                        .build(kit),
                )
                .child(
                    Button::new("Settings")
                        .variant(ButtonVariant::GhostMuted)
                        .on_press(|state: &mut State| {
                            state.playback.settings_open = !state.playback.settings_open;
                        })
                        .build(kit),
                ),
        );

    let mut video = el()
        .key("video")
        .role("img")
        .label("Video surface")
        .w_full()
        .h_full()
        .grow(1.0)
        .fill(Color::BLACK)
        .hover_group();
    if let Some(player) = showing {
        video = video.video(player, SurfaceFit::Fit);
    }
    if state.playback.ended {
        video = video.center().child(end_card(state, kit));
    } else if showing.is_none() {
        video = video.center().child(
            col()
                .gap(4.0)
                .items_center()
                .child(
                    text(if state.playback.loading {
                        "Loading stream..."
                    } else {
                        "No stream attached"
                    })
                    .font(kit.ty.ui_medium)
                    .color(kit.c.text_muted),
                )
                .child(
                    text(
                        state
                            .playback
                            .error
                            .clone()
                            .unwrap_or_else(|| "Press Play to start".to_string()),
                    )
                    .font(kit.ty.small)
                    .color(kit.c.text_faint),
                ),
        );
    }

    let state_label = match player.map(Player::state) {
        None => "Idle".to_string(),
        Some(PlayerState::Loading) => "Loading".to_string(),
        Some(PlayerState::Playing) => "Playing".to_string(),
        Some(PlayerState::Ready) => "Paused".to_string(),
        Some(PlayerState::Ended) => "Ended".to_string(),
        Some(PlayerState::Failed(error)) => format!("Failed: {error}"),
        Some(_) => "Idle".to_string(),
    };

    let current = state.playback.position;
    let duration = state.playback.duration;

    let play_pause = IconButton::new(if playing { &icons::PAUSE } else { &icons::PLAY })
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .label(if playing { "Pause" } else { "Play" })
        .on_press(toggle)
        .build(kit);
    let back = Button::new("-10s")
        .variant(ButtonVariant::Ghost)
        .on_press(|state: &mut State| {
            let target = state.playback.position - 10.0;
            seek_to(state, target);
        })
        .build(kit);
    let forward = Button::new("+30s")
        .variant(ButtonVariant::Ghost)
        .on_press(|state: &mut State| {
            let target = state.playback.position + 30.0;
            seek_to(state, target);
        })
        .build(kit);

    let buffered = state
        .playback
        .buffered
        .max(current)
        .min(duration.max(current));
    let seek = Slider::new("seek", current as f32)
        .range(0.0..=duration.max(1.0) as f32)
        .fill()
        .label("Seek")
        .hide_label()
        .value_text(format!(
            "{} / {} · {} ready",
            format_time(current),
            format_time(duration),
            format_time(buffered)
        ))
        .on_change(|state: &mut State, value, done| {
            if done {
                seek_to(state, value as f64);
            } else {
                state.playback.position = value as f64;
            }
        })
        .build(kit);

    let client_buffered = (state.playback.base + state.playback.client_buffered).min(buffered);
    let time_label = text(format!(
        "{} / {} · {} buf · {} enc",
        format_time(current),
        format_time(duration),
        format_time(client_buffered),
        format_time(buffered)
    ))
    .font(kit.ty.small)
    .color(kit.c.text_muted);

    let muted = state.playback.muted;
    let mute = IconButton::new(if muted { &icons::MUTED } else { &icons::VOLUME })
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .label(if muted { "Unmute" } else { "Mute" })
        .on_press(|state: &mut State| {
            let muted = !state.playback.muted;
            state.playback.muted = muted;
            if let Some(player) = &state.playback.player {
                player.set_muted(muted);
            }
        })
        .build(kit);

    let volume_value = if state.playback.volume > 0.0 {
        state.playback.volume as f32
    } else {
        0.8
    };
    let volume = Slider::new("volume", volume_value)
        .range(0.0..=1.0)
        .width(120.0)
        .label("Volume")
        .hide_label()
        .on_change(|state: &mut State, value, _done| {
            state.playback.volume = f64::from(value);
            let unmute = value > 0.0 && state.playback.muted;
            if unmute {
                state.playback.muted = false;
            }
            if let Some(player) = &state.playback.player {
                player.set_volume(value);
                if unmute {
                    player.set_muted(false);
                }
            }
        })
        .build(kit);

    let full = cx.is_full_screen();
    let fullscreen = IconButton::new(if full {
        &icons::EXIT_FULLSCREEN
    } else {
        &icons::FULLSCREEN
    })
    .variant(IconButtonVariant::Ghost)
    .control_size(ControlSize::Large)
    .label(if full {
        "Exit fullscreen"
    } else {
        "Fullscreen"
    })
    .on_press_tx(|_: &mut State, tx| tx.toggle_full_screen())
    .build(kit);
    let pip = IconButton::new(&icons::PIP)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .label("Picture-in-Picture")
        .on_press(|state: &mut State| {
            if let Some(player) = &state.playback.player {
                crate::hls::request_picture_in_picture(player);
            }
        })
        .build(kit);

    let buttons = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(play_pause)
        .children(episode_button(
            kit,
            &icons::PREVIOUS,
            "Previous episode",
            &state.playback.previous_episode,
        ))
        .child(back)
        .child(forward)
        .children(episode_button(
            kit,
            &icons::NEXT,
            "Next episode",
            &state.playback.next_episode,
        ))
        .child(time_label)
        .child(el().grow(1.0))
        .child(mute)
        .child(volume)
        .child(gear_menu(state, kit, &mut layer))
        .child(pip)
        .child(fullscreen);
    let controls = col()
        .role("group")
        .label("Player controls")
        .w_full()
        .gap(4.0)
        .px(16.0)
        .py(8.0)
        .fill(Color::BLACK.alpha(0.6))
        // Over a playing picture the bar shows on hover only, when the user asked for that.
        .group_opacity(
            if playing && state.player_settings.auto_hide && !state.playback.gear_open {
                0.0
            } else {
                1.0
            },
            1.0,
        )
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .child(seek)
        .child(buttons);

    let status = row()
        .w_full()
        .px(16.0)
        .py(4.0)
        .justify_between()
        .child(
            text(format!(
                "{state_label} / {} / {}",
                state.playback.container, state.playback.video_codec
            ))
            .font(kit.ty.small)
            .color(kit.c.text_muted),
        )
        .child(
            text(state.playback.error.clone().unwrap_or_default())
                .font(kit.ty.small)
                .color(kit.c.text_faint),
        );

    // Cue times are movie time, like `position`. Drawn here because browser cues never
    // reach the frames Rune copies out of the video element.
    let cue = if showing.is_some() {
        crate::hls::subtitle_at(current)
    } else {
        String::new()
    };
    if !cue.is_empty() {
        video = video.child(
            row()
                .justify_center()
                .pin(Some(16.0), None, Some(16.0), Some(104.0))
                .child(
                    text(cue)
                        .font(kit.ty.ui_medium)
                        .color(Color::WHITE)
                        .px(8.0)
                        .py(4.0)
                        .radius(kit.radius.sm)
                        .fill(Color::BLACK.alpha(0.75)),
                ),
        );
    }
    // Near the end of an episode, offer the next one on the picture, as streaming apps do.
    if let Some(next) = state.playback.next_episode.clone().filter(|_| {
        showing.is_some()
            && duration > 0.0
            && duration - current <= UP_NEXT_SECONDS.min(duration * 0.1)
    }) {
        video = video.child(
            el().pin(None, Some(16.0), Some(16.0), None).child(
                Button::new(format!("Next episode · {}", next.label()))
                    .variant(ButtonVariant::Contrast)
                    .on_press(move |state: &mut State| open_episode(state, &next))
                    .build(kit),
            ),
        );
    }
    let video = video.child(controls);
    if cx.is_full_screen() {
        return root(video, layer);
    }
    // Side panels open beside the picture, so it keeps playing in view.
    let mut side = col()
        .w(360.0)
        .h_full()
        .gap(12.0)
        .px(8.0)
        .scroll(rune::ScrollSpec::default());
    let mut side_open = false;
    for (open, panel) in [
        (
            state.playback.settings_open,
            settings_panel as fn(&State, &Kit) -> El,
        ),
        (state.playback.queue_open, queue_panel),
        (state.playback.tracks_open, tracks_panel),
    ] {
        if open {
            side = side.child(panel(state, kit));
            side_open = true;
        }
    }
    let mut stage = row().w_full().grow(1.0).child(video);
    if side_open {
        stage = stage.child(side);
    }
    let layout = col()
        .w_full()
        .h_full()
        .child(title_bar)
        .child(stage)
        .child(status);
    root(layout, layer)
}

/// Which submenu of the player's gear menu is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GearSub {
    #[default]
    None,
    Speed,
    Quality,
    Transcode,
}

/// The gear button over the picture and its menu: playback speed, stream quality and
/// transcode preset, each a submenu of checked choices.
fn gear_menu(state: &State, kit: &Kit, layer: &mut Vec<El>) -> El {
    let sub = state.playback.gear_sub;
    let rate = if state.playback.rate > 0.0 {
        state.playback.rate as f32
    } else {
        1.0
    };
    let speeds = RATES
        .iter()
        .map(|&choice| {
            MenuEntry::item(
                MenuItem::new(format!("{choice}x"))
                    .checked((rate - choice).abs() < 0.01)
                    .on_select(move |state: &mut State| {
                        close_gear(state);
                        set_rate(state, choice);
                    }),
            )
        })
        .collect();
    let qualities = QUALITIES
        .iter()
        .map(|&choice| {
            MenuEntry::item(
                MenuItem::new(choice)
                    .checked(state.playback.quality == choice)
                    .on_select(move |state: &mut State| {
                        close_gear(state);
                        restart_with(state, |p| &mut p.quality, choice);
                    }),
            )
        })
        .collect();
    let presets = SPEEDS
        .iter()
        .map(|&choice| {
            MenuEntry::item(
                MenuItem::new(choice)
                    .checked(state.playback.speed == choice)
                    .on_select(move |state: &mut State| {
                        close_gear(state);
                        restart_with(state, |p| &mut p.speed, choice);
                    }),
            )
        })
        .collect();
    let open_sub = |which: GearSub| {
        move |state: &mut State, open: bool| {
            state.playback.gear_sub = if open { which } else { GearSub::None };
        }
    };
    Menu::new("player-gear")
        .label("Player options")
        .trigger(
            IconButton::new(&icons::GEAR)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .label("Player options")
                .expanded(state.playback.gear_open)
                .on_press(|state: &mut State| state.playback.gear_open = !state.playback.gear_open)
                .build(kit),
        )
        .placement(Placement::TopEnd)
        .item(
            MenuItem::new("Speed")
                .badge(format!("{rate}x"))
                .submenu(speeds, sub == GearSub::Speed)
                .on_submenu(open_sub(GearSub::Speed))
                .submenu_placement(Placement::LeftEnd),
        )
        .item(
            MenuItem::new("Quality")
                .badge(state.playback.quality.clone())
                .submenu(qualities, sub == GearSub::Quality)
                .on_submenu(open_sub(GearSub::Quality))
                .submenu_placement(Placement::LeftEnd),
        )
        .item(
            MenuItem::new("Transcode")
                .badge(state.playback.speed.clone())
                .submenu(presets, sub == GearSub::Transcode)
                .on_submenu(open_sub(GearSub::Transcode))
                .submenu_placement(Placement::LeftEnd),
        )
        .open(state.playback.gear_open)
        .on_close(|state: &mut State| state.playback.gear_open = false)
        .build(kit, layer)
}

/// Seconds before the end of an episode when the picture offers the next one (at most the
/// last tenth, so a short clip does not show it from the start).
const UP_NEXT_SECONDS: f64 = 30.0;

/// An icon button that opens a queue neighbour, when there is one.
fn episode_button(
    kit: &Kit,
    icon: &'static rune::Icon,
    label: &str,
    episode: &Option<crate::QueueEpisode>,
) -> Option<El> {
    let episode = episode.clone()?;
    let button = IconButton::new(icon)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .label(format!("{label}: {}", episode.label()))
        .on_press(move |state: &mut State| open_episode(state, &episode))
        .build(kit);
    Some(button)
}

/// Checked items keep a menu open; the player's choices close it like a pick should.
fn close_gear(state: &mut State) {
    state.playback.gear_open = false;
    state.playback.gear_sub = GearSub::None;
}

fn set_rate(state: &mut State, rate: f32) {
    state.playback.rate = f64::from(rate);
    if let Some(player) = &state.playback.player {
        player.set_rate(rate);
    }
}

/// Change a stream setting that needs a new transcode, resuming where the viewer is.
fn restart_with(state: &mut State, field: fn(&mut PlaybackState) -> &mut String, value: &str) {
    if field(&mut state.playback) == value {
        return;
    }
    save(state);
    state.playback.start_hint = state.playback.position;
    *field(&mut state.playback) = value.to_string();
    load(state);
}

type ChipAction = Box<dyn Fn(&mut State)>;

fn chips(kit: &Kit, label: &str, items: impl Iterator<Item = (String, bool, ChipAction)>) -> El {
    let mut row = row().w_full().flex_wrap().gap(8.0).items_center().child(
        text(format!("{label}:"))
            .font(kit.ty.small)
            .color(kit.c.text_muted),
    );
    for (title, active, action) in items {
        let button = Button::new(title)
            .variant(if active {
                ButtonVariant::Contrast
            } else {
                ButtonVariant::Outline
            })
            .on_press(move |state: &mut State| action(state))
            .build(kit);
        row = row.child(button);
    }
    row
}
