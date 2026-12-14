use crate::catalog;
use crate::components::{self, shelf};
use crate::screens::titles::{entry_tile, open_item, showcase, streaming, tile};
use crate::theme::tokens;
use crate::{LibraryItem, State, format_time, i18n};
use rune::{Cx, El, col, el, row};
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
    // The streaming layout runs edge to edge (the shell drops its padding for it): wide
    // stills instead of posters, rows inset by the page gutter, a hero on top.
    let wide = streaming(state);
    let gutter = if wide { tokens::PAGE_GUTTER } else { 0.0 };

    // Started items play straight away, where the viewer stopped.
    let resume: Vec<El> = catalog::continue_watching(&state.library)
        .into_iter()
        .take(12)
        .map(|item| {
            let at = t("Resume at {t}").replace("{t}", &format_time(item.resume_seconds));
            let caption = match item.episode {
                Some(episode) => format!("S{} E{episode} · {at}", item.season_number()),
                None => at,
            };
            play_card(state, kit, "resume", item, caption)
        })
        .collect();
    let next: Vec<El> = catalog::next_up(&state.library)
        .into_iter()
        .take(12)
        .map(|item| play_card(state, kit, "next", item, item.episode_label()))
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
        recent.push(tile(
            state,
            kit,
            "recent",
            item,
            &title,
            caption,
            false,
            wide,
            move |s: &mut State| open_item(s, id.clone()),
        ));
    }

    let mut body = col().w_full().gap(if wide { 24.0 } else { 32.0 });
    let mut rows: Vec<El> = Vec::new();
    if wide {
        if let Some((ambient, hero)) = showcase(state, kit) {
            body = body.child(ambient).child(hero);
        }
    } else if let Some(summary) = summary(state, kit) {
        body = body.child(summary);
    }
    for (title, cards) in [
        ("Continue watching", resume),
        ("Next up", next),
        ("Recently added", recent),
    ] {
        if !cards.is_empty() {
            rows.push(shelf::<State>(kit, &t(title), gutter, cards));
        }
    }

    // One row per media type; its "See all" carries on into Library already filtered to
    // it, so browsing a category never feels like a different screen.
    let entries = catalog::entries(&state.library);
    for kind in catalog::KINDS {
        let cards: Vec<El> = entries
            .iter()
            .filter(|entry| catalog::matches_kind(entry, kind))
            .take(12)
            .map(|entry| entry_tile(state, kit, kind, entry, false, wide))
            .collect();
        if !cards.is_empty() {
            rows.push(components::shelf_linked(
                kit,
                &t(kind),
                &t("See all"),
                gutter,
                cards,
                move |s: &mut State| {
                    s.library_filter = kind.to_string();
                    s.screen = crate::Screen::Library;
                },
            ));
        }
    }
    // The rows rise in one after another as Home first fills.
    let count = rows.len();
    let stagger = rune::Stagger::new(0.06);
    body = body.children(rows.into_iter().enumerate().map(|(i, shelf)| {
        shelf
            .transition(rune::Transition::offset(0.0, 18.0).combined(rune::Transition::opacity()))
            .enter_delay(stagger.delay(i, count))
    }));
    // Room under the last row, which a full-bleed page has no padding to give.
    if wide {
        body = body.child(el().h(tokens::SPACE_4 * 2.0));
    }
    body
}

/// Counters the server already sends: no extra request, and it tells a newcomer that the
/// library is not empty.
fn summary(state: &State, kit: &Kit) -> Option<El> {
    let total: i64 = state.stats.total;
    if total <= 0 {
        return None;
    }
    let counts = [
        (i18n::t(state.lang, "Movies"), state.stats.movies),
        (i18n::t(state.lang, "Series"), state.stats.series),
        (i18n::t(state.lang, "Anime"), state.stats.anime),
        (i18n::t(state.lang, "Music"), state.stats.music),
    ];
    let mut summary = row().w_full().flex_wrap().gap(8.0).child(components::chip(
        kit,
        i18n::t(state.lang, "{n} titles").replace("{n}", &total.to_string()),
    ));
    for (label, count) in counts.into_iter().filter(|(_, count)| *count > 0) {
        summary = summary.child(components::chip(kit, format!("{label} · {count}")));
    }
    Some(summary)
}

/// A card that starts playback of `item` when pressed.
fn play_card(state: &State, kit: &Kit, row: &str, item: &LibraryItem, caption: String) -> El {
    let title = item.series_name().unwrap_or_else(|| item.title.clone());
    let id = item.id.clone();
    let wide = streaming(state);
    tile(
        state,
        kit,
        row,
        item,
        &title,
        caption,
        false,
        wide,
        move |s: &mut State| crate::screens::player::open(s, id.clone()),
    )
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
