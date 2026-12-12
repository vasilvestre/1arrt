use crate::catalog::{self, Entry};
use crate::components::{self, media_card, shelf};
use crate::{LibraryItem, State, format_time, i18n};
use rune::{Cx, El, SurfaceFit, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    if state.library.is_empty() && !state.library_loaded {
        return loading(kit);
    }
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
            None => (item.title.clone(), item.caption(state.lang)),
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
    // Counters the server already sends: no extra request, and it tells a newcomer that the
    // library is not empty.
    let counts = [
        (i18n::t(state.lang, "Movies"), state.stats.movies),
        (i18n::t(state.lang, "Series"), state.stats.series),
        (i18n::t(state.lang, "Anime"), state.stats.anime),
        (i18n::t(state.lang, "Music"), state.stats.music),
    ];
    let total: i64 = state.stats.total;
    if total > 0 {
        let mut summary = row().w_full().flex_wrap().gap(8.0);
        summary = summary.child(components::chip(
            kit,
            i18n::t(state.lang, "{n} titles").replace("{n}", &total.to_string()),
        ));
        for (label, count) in counts.into_iter().filter(|(_, count)| *count > 0) {
            summary = summary.child(components::chip(kit, format!("{label} · {count}")));
        }
        body = body.child(summary);
    }
    if state.ui_layout == "Streaming" {
        if let Some(item) = catalog::continue_watching(&state.library)
            .into_iter()
            .next()
            .or_else(|| catalog::next_up(&state.library).into_iter().next())
            .or_else(|| state.library.first())
        {
            let title = item.series_name().unwrap_or_else(|| item.title.clone());
            let caption = item.caption(state.lang);
            let id = item.id.clone();
            let poster = state.poster(item);
            let lead = if item.in_progress() {
                format!(
                    "Pick up where you left off · {}",
                    format_time(item.resume_seconds)
                )
            } else if item.watched {
                "Watched · watch again".to_string()
            } else {
                "Start watching".to_string()
            };
            let initial = title.chars().next().unwrap_or(' ');
            let mut picture = el()
                .w(120.0)
                .h(180.0)
                .radius(kit.radius.md)
                .fill(kit.c.layer_03)
                .items_center()
                .justify_center()
                .child(
                    text(initial.to_string())
                        .font(TextStyle::new(40.0, 700.0))
                        .color(kit.c.text_faint),
                );
            if let Some(url) = poster {
                picture = picture.web_image_fit(&url, SurfaceFit::Fill);
            }
            body = body.child(
                row()
                    .w_full()
                    .gap(20.0)
                    .padding(16.0)
                    .radius(kit.radius.lg)
                    .fill(kit.c.layer_02)
                    .items_center()
                    .child(picture)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(8.0)
                            .child(
                                text(title)
                                    .font(TextStyle::new(24.0, 700.0))
                                    .color(kit.c.text_base)
                                    .truncate(),
                            )
                            .child(
                                text(format!("{lead} · {caption}"))
                                    .font(kit.ty.small)
                                    .color(kit.c.text_muted)
                                    .truncate(),
                            )
                            .child(
                                row().child(
                                    Button::new("Play")
                                        .variant(ButtonVariant::Submit)
                                        .on_press(move |s: &mut State| {
                                            crate::screens::player::open(s, id.clone())
                                        })
                                        .build(kit),
                                ),
                            ),
                    ),
            );
        }
    }
    for (title, cards) in [
        ("Continue watching", resume),
        ("Next up", next),
        ("Recently added", recent),
    ] {
        if !cards.is_empty() {
            body = body.child(shelf(kit, &t(title), cards));
        }
    }

    // One row per media type, posters first; its "See all" carries on into Library
    // already filtered to it, so browsing a category never feels like a different screen.
    let entries = catalog::entries(&state.library);
    for kind in catalog::KINDS {
        let cards: Vec<El> = entries
            .iter()
            .filter(|entry| catalog::matches_kind(entry, kind))
            .take(12)
            .map(|entry| entry_card(state, kit, entry, false))
            .collect();
        if !cards.is_empty() {
            body = body.child(components::shelf_linked(
                kit,
                kind,
                cards,
                move |s: &mut State| {
                    s.library_filter = kind.to_string();
                    s.screen = crate::Screen::Library;
                },
            ));
        }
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
        Entry::Item(item) => (item.id.clone(), item.caption(state.lang)),
        Entry::Series(series) => {
            let lang = state.lang;
            let total = series.episodes.len();
            let mut caption = match series.watched() {
                0 => crate::i18n::episodes(lang, total),
                done if done == total => crate::i18n::t(lang, "Watched"),
                done => format!(
                    "{done} / {total} {}",
                    crate::i18n::t(lang, "Watched").to_lowercase()
                ),
            };
            let first = series.episodes[0];
            if let Some(quality) = catalog::quality_of(&first.path) {
                caption.push_str(&format!(" · {quality}"));
            }
            if first.monitor_mode == "none" {
                caption.push_str(&format!(" · {}", crate::i18n::t(lang, "Not monitored")));
            }
            (first.id.clone(), caption)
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
    state.details = None;
    state.series_episodes.clear();
    state.screen = if episode {
        crate::Screen::Seasons
    } else {
        crate::Screen::ItemDetail
    };
    if state.caps.tmdb {
        crate::client::spawn_get(&format!("items/{id}/details"), |s, body| {
            crate::responses::apply_details(s, &body);
        });
    }
    if episode && state.caps.tmdb {
        crate::client::spawn_get(&format!("items/{id}/episodes"), |s, body| {
            crate::responses::apply_series_episodes(s, &body);
        });
    }
}

/// Open one episode file on its own page. The seasons list stays loaded behind it,
/// so Back returns to the season the viewer came from.
pub fn open_episode(state: &mut State, id: String) {
    state.selected_item = Some(id.clone());
    state.episode_details = None;
    state.screen = crate::Screen::Episode;
    if state.caps.tmdb {
        crate::client::spawn_get(&format!("items/{id}/episode-details"), |s, body| {
            crate::responses::apply_episode_details(s, &body);
        });
    }
}

fn loading(kit: &Kit) -> El {
    let mut page = col().w_full().gap(24.0);
    for section in 0..2 {
        page = page.child(
            col()
                .w_full()
                .gap(12.0)
                .child(components::skeleton(kit, 180.0, 18.0))
                .child(row().w_full().gap(16.0).children((0..6).map(|i| {
                    col()
                        .gap(8.0)
                        .child(components::skeleton(
                            kit,
                            components::CARD_W,
                            components::CARD_W * 1.5,
                        ))
                        .child(components::skeleton(kit, components::CARD_W * 0.7, 12.0))
                        .key(format!("home-loading-{section}-{i}"))
                }))),
        );
    }
    page
}
