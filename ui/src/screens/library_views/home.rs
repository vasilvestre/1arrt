use crate::catalog::{self, Entry};
use crate::components::{self, media_card, shelf};
use crate::{LibraryItem, State, format_time, i18n};
use rune::{Cx, El, col};
use rune_kit::{Button, ButtonVariant, Kit};

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    if state.library.is_empty() {
        return col()
            .w_full()
            .gap(16.0)
            .items_center()
            .child(components::empty_state(
                kit,
                "No media yet",
                "Tell onerarrt where your media is and it will find the rest.",
            ))
            .child(
                Button::new(i18n::t(state.lang, "Get started"))
                    .variant(ButtonVariant::Submit)
                    .on_press(|s: &mut State| crate::screens::settings::setup::start(s))
                    .build(kit),
            );
    }
    let t = |key| i18n::t(state.lang, key);

    // Started items play straight away, where the viewer stopped.
    let resume: Vec<El> = catalog::continue_watching(&state.library)
        .into_iter()
        .take(12)
        .map(|item| {
            let at = format!("Resume at {}", format_time(item.resume_seconds));
            let caption = match item.episode {
                Some(episode) => format!("S{} E{episode} · {at}", item.season_number()),
                None => at,
            };
            play_card(state, kit, item, caption)
        })
        .collect();
    let next: Vec<El> = catalog::next_up(&state.library)
        .into_iter()
        .take(12)
        .map(|item| play_card(state, kit, item, item.episode_label()))
        .collect();

    // Recently added files, with a series shown once however many episodes arrived.
    let mut seen: Vec<String> = Vec::new();
    let mut recent: Vec<El> = Vec::new();
    for item in &state.latest {
        let key = item.series_name().unwrap_or_else(|| item.id.clone());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let (title, caption) = match item.series_name() {
            Some(series) => (series, item.episode_label()),
            None => (item.title.clone(), item.caption()),
        };
        let id = item.id.clone();
        recent.push(media_card(
            kit,
            &title,
            caption,
            false,
            state.poster(item).as_deref(),
            move |s: &mut State| open_item(s, id.clone()),
        ));
    }

    let mut body = col().w_full().gap(32.0);
    for (title, cards) in [
        ("Continue watching", resume),
        ("Next up", next),
        ("Recently added", recent),
    ] {
        if !cards.is_empty() {
            body = body.child(shelf(kit, &t(title), cards));
        }
    }

    // A first visit has nothing to resume: show the library itself.
    if catalog::continue_watching(&state.library).is_empty()
        && catalog::next_up(&state.library).is_empty()
    {
        let all: Vec<El> = catalog::entries(&state.library)
            .iter()
            .take(18)
            .map(|entry| entry_card(state, kit, entry, false))
            .collect();
        body = body.child(shelf(kit, &t("Library"), all));
    }
    body
}

/// A card that starts playback of `item` when pressed.
fn play_card(state: &State, kit: &Kit, item: &LibraryItem, caption: String) -> El {
    let title = item.series_name().unwrap_or_else(|| item.title.clone());
    let id = item.id.clone();
    let poster = state.poster(item);
    media_card(
        kit,
        &title,
        caption,
        false,
        poster.as_deref(),
        move |s: &mut State| crate::screens::player::open(s, id.clone()),
    )
}

/// The card for a library entry: a movie opens its page, a series its episode list.
pub fn entry_card(state: &State, kit: &Kit, entry: &Entry, selected: bool) -> El {
    let (id, caption) = match entry {
        Entry::Item(item) => (item.id.clone(), item.caption()),
        Entry::Series(series) => {
            let total = series.episodes.len();
            let caption = match series.watched() {
                0 => format!("{total} episodes"),
                done if done == total => "Watched".to_string(),
                done => format!("{done} / {total} watched"),
            };
            (series.episodes[0].id.clone(), caption)
        }
    };
    let caption = match entry {
        Entry::Item(item) if item.watched => format!("{caption} · Watched"),
        Entry::Item(item) if item.in_progress() => {
            format!("{caption} · {} in", format_time(item.resume_seconds))
        }
        _ => caption,
    };
    media_card(
        kit,
        entry.title(),
        caption,
        selected,
        state.poster(entry.first()).as_deref(),
        move |s: &mut State| {
            if s.library_selecting {
                crate::screens::library::toggle_selection(s, &id);
            } else {
                open_item(s, id.clone());
            }
        },
    )
}

/// Open an item: series episodes go to the Seasons screen, which also asks TMDB what is missing.
pub fn open_item(state: &mut State, id: String) {
    let episode = state
        .library
        .iter()
        .any(|item| item.id == id && item.is_episode());
    if !matches!(
        state.screen,
        crate::Screen::ItemDetail | crate::Screen::Seasons
    ) {
        state.back_screen = state.screen;
    }
    state.selected_item = Some(id.clone());
    state.missing_episodes.clear();
    state.screen = if episode {
        crate::Screen::Seasons
    } else {
        crate::Screen::ItemDetail
    };
    if episode && state.caps.tmdb {
        crate::client::spawn_get(&format!("items/{id}/missing-episodes"), |s, body| {
            crate::responses::apply_missing_episodes(s, &body);
        });
    }
}
