use crate::catalog::{self, Entry};
use crate::components::{self, media_card, shelf};
use crate::theme::tokens;
use crate::{ItemDetails, LibraryItem, State, format_time, i18n};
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
        let heroes = heroes(state);
        if let Some(item) = heroes.get(state.hero_at % heroes.len().max(1)) {
            body = body
                .child(components::ambient(
                    kit,
                    state.backdrop(item).as_ref(),
                    &item.id,
                ))
                .child(hero(state, kit, item, heroes.len()));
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

/// Whether Home shows the streaming layout: full bleed, hero, wide stills.
pub fn streaming(state: &State) -> bool {
    state.ui_layout == "Streaming"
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

/// What the streaming Home knows of `item` beyond the library row: its details, once asked.
fn preview_of<'a>(state: &'a State, item: &LibraryItem) -> Option<&'a ItemDetails> {
    state.previews.get(&item.id).and_then(Option::as_ref)
}

/// Ask once for `id`'s synopsis and facts, for the hero or an open tile.
fn request_preview(state: &mut State, id: &str) {
    if !state.caps.tmdb || state.previews.contains_key(id) {
        return;
    }
    state.previews.insert(id.to_string(), None);
    let id = id.to_string();
    crate::client::spawn_get(&format!("items/{id}/details"), move |s, body| {
        crate::responses::apply_preview(s, id.clone(), &body);
    });
}

/// One line of facts: where to resume, then year, length and genres once the details are
/// in, else what the library row says.
fn facts(state: &State, item: &LibraryItem, details: Option<&ItemDetails>) -> String {
    let mut facts = facts_but_genres(state, item, details);
    if let Some(d) = details {
        facts.extend(d.genres.iter().take(3).cloned());
    }
    facts.join(" · ")
}

/// [`facts`] without the genres, which the hero shows as pills.
fn facts_but_genres(
    state: &State,
    item: &LibraryItem,
    details: Option<&ItemDetails>,
) -> Vec<String> {
    let mut facts: Vec<String> = Vec::new();
    if item.in_progress() {
        facts.push(
            i18n::t(state.lang, "Resume at {t}").replace("{t}", &format_time(item.resume_seconds)),
        );
    }
    match details {
        Some(d) => {
            if let Some(year) = d.release_date.as_deref().and_then(|date| date.get(..4)) {
                facts.push(year.to_string());
            }
            if let Some(minutes) = d.runtime_minutes.filter(|m| *m > 0) {
                facts.push(format!("{} h {:02}", minutes / 60, minutes % 60));
            }
        }
        None => facts.push(item.caption(state.lang)),
    }
    facts
}

/// The titles Home's hero rotates through: those whose backdrop loads (or is still loading).
fn heroes(state: &State) -> Vec<&LibraryItem> {
    catalog::heroes(&state.library, &state.latest, |item| {
        state.backdrop(item).is_some()
    })
}

/// How long a hero title stays: with its clip playing, long enough to see the clip through.
const HERO_STILL_SECONDS: f64 = 10.0;
const HERO_CLIP_SECONDS: f64 = 24.0;
/// How long the hero's still shows before its clip starts.
const HERO_CLIP_AFTER: f64 = 3.0;

/// Move Home's hero along on its own: start the shown title's clip after a moment, and turn
/// to the next title once it has had its time. Stops the clip when Home is left.
pub fn poll_hero(state: &mut State, clock: f64, tx: &mut rune::Tx) -> bool {
    if state.screen != crate::Screen::Home || !streaming(state) {
        state.hero_since = 0.0;
        return state.hero_clip.take().is_some();
    }
    let Some((id, count)) = ({
        let heroes = heroes(state);
        heroes
            .get(state.hero_at % heroes.len().max(1))
            .map(|item| (item.id.clone(), heroes.len()))
    }) else {
        return false;
    };
    tx.wake_after(std::time::Duration::from_millis(500));
    if state.hero_since <= 0.0 {
        state.hero_since = clock;
    }
    let age = clock - state.hero_since;
    let playing = state
        .hero_clip
        .as_ref()
        .is_some_and(|(_, clip)| clip.state() == rune::PlayerState::Playing);
    let stay = if playing {
        HERO_CLIP_SECONDS
    } else {
        HERO_STILL_SECONDS
    };
    if count > 1 && age >= stay {
        step_hero(state, 1);
        return true;
    }
    if age >= HERO_CLIP_AFTER && state.hero_clip.is_none() {
        state.hero_clip = start_clip(&id, &id);
        return state.hero_clip.is_some();
    }
    // The clip's waker redraws when it starts playing.
    false
}

/// Turn the hero `way` titles along, its clock and clip starting over.
fn step_hero(state: &mut State, way: isize) {
    state.hero_at = state.hero_at.wrapping_add_signed(way);
    state.hero_since = 0.0;
    state.hero_clip = None;
}

/// The hero for `item`, one of `count` it rotates through: backdrop or clip, logo or title,
/// facts, genres and synopsis. The synopsis comes from the details endpoint, asked once when
/// a hero for this item first appears.
fn hero(state: &State, kit: &Kit, item: &LibraryItem, count: usize) -> El {
    let t = |key| i18n::t(state.lang, key);
    let details = preview_of(state, item);
    let title = details
        .and_then(|d| d.title.clone())
        .or_else(|| item.series_name())
        .unwrap_or_else(|| item.title.clone());
    let overview = details.and_then(|d| d.overview.clone()).unwrap_or_default();
    let genres = details.map(|d| d.genres.clone()).unwrap_or_default();
    let facts = facts_but_genres(state, item, details).join(" · ");
    let badge = if item.in_progress() {
        t("Continue watching")
    } else if item.series_name().is_some()
        && catalog::next_up(&state.library)
            .iter()
            .any(|next| next.id == item.id)
    {
        t("Up next")
    } else {
        t("New")
    };
    let clip = state
        .hero_clip
        .as_ref()
        .filter(|(shown, _)| *shown == item.id)
        .map(|(_, clip)| clip);
    let backdrop = state.backdrop(item);
    let logo = state.logo(item);
    let (play, info) = (t("Play"), t("More info"));
    let id = item.id.clone();
    let play_id = id.clone();
    let fetch_id = id.clone();
    components::hero_banner(
        kit,
        components::Hero {
            badge: &badge,
            title: &title,
            logo: logo.as_ref(),
            facts: &facts,
            genres: &genres,
            overview: &overview,
            backdrop: backdrop.as_ref(),
            clip,
            at: state.hero_at % count.max(1),
            count,
            play: &play,
            info: &info,
        },
        tokens::PAGE_GUTTER,
        move |s: &mut State| crate::screens::player::open(s, play_id.clone()),
        move |s: &mut State| open_item(s, id.clone()),
        |s: &mut State, way| step_hero(s, way),
    )
    .key(format!("hero-{fetch_id}"))
    .on_mount(move |s: &mut State, _: &mut rune::Tx| request_preview(s, &fetch_id))
}

/// A poster tile for `item` in `row`, or a wide still when `wide`, which opens into a
/// preview while the pointer rests on it.
#[allow(clippy::too_many_arguments)]
fn tile(
    state: &State,
    kit: &Kit,
    row: &str,
    item: &LibraryItem,
    title: &str,
    caption: String,
    selected: bool,
    wide: bool,
    on_press: impl Fn(&mut State) + 'static,
) -> El {
    if !wide {
        return media_card(
            kit,
            title,
            caption,
            selected,
            state.poster(item).as_deref(),
            on_press,
        );
    }
    let key = format!("{row}:{}", item.id);
    let open = state.open_tile.as_deref() == Some(key.as_str());
    let details = preview_of(state, item);
    let facts = facts(state, item, details);
    let overview = details.and_then(|d| d.overview.clone()).unwrap_or_default();
    let clip = state
        .tile_clip
        .as_ref()
        .filter(|(shown, _)| *shown == key)
        .map(|(_, clip)| clip);
    let play = i18n::t(state.lang, "Play");
    let preview = open.then_some(components::Preview {
        facts: &facts,
        overview: &overview,
        clip,
        play: &play,
    });
    let play_id = item.id.clone();
    let hover_id = item.id.clone();
    let tile_key = format!("tile-{row}-{}", item.id);
    let hover_key = tile_key.clone();
    components::media_card_wide(
        kit,
        title,
        caption,
        state.still(item).as_deref(),
        preview,
        on_press,
        move |s: &mut State| crate::screens::player::open(s, play_id.clone()),
        move |s: &mut State, over, tx: &mut rune::Tx| {
            if over {
                s.open_tile = Some(key.clone());
                request_preview(s, &hover_id);
                s.tile_clip = start_clip(&key, &hover_id);
                // A tile at the row's right edge opens past it: bring the whole of it in.
                tx.scroll_into_view(hover_key.clone());
            } else if s.open_tile.as_deref() == Some(key.as_str()) {
                s.open_tile = None;
                s.tile_clip = None;
            }
        },
    )
    .key(tile_key)
}

/// Start `id`'s silent preview clip for the tile `key`. Browsers only: native builds have
/// no video backend here. The server cuts the clip on first request, so the still stays
/// until the clip plays.
#[cfg(target_arch = "wasm32")]
fn start_clip(key: &str, id: &str) -> Option<(String, rune::Player)> {
    // A clip runs as a pull-driven surface, which forces a full view rebuild on every one of its
    // frames. While the page paints on the CPU canvas that rebuild is what makes Home stutter, so
    // the clip waits for a GPU device, and a page that never gets one keeps its still.
    rune::gpu_ready_instant()?;
    // The player takes only absolute URLs: resolve against the page, as images do.
    let location = web_sys::window()?.location();
    let page = location.pathname().ok()?;
    let dir = &page[..=page.rfind('/')?];
    let origin = location.origin().ok()?;
    let clip = rune::Player::url(format!("{origin}{dir}api/v1/items/{id}/preview"));
    if let Some(waker) = crate::catalog::backdrop::waker() {
        clip.set_waker(waker);
    }
    // Browsers only autoplay muted media.
    clip.set_muted(true);
    clip.set_looping(true);
    clip.play();
    Some((key.to_string(), clip))
}

#[cfg(not(target_arch = "wasm32"))]
fn start_clip(_: &str, _: &str) -> Option<(String, rune::Player)> {
    None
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

/// The card for a library entry: a movie opens its page, a series its episode list.
pub fn entry_card(state: &State, kit: &Kit, entry: &Entry, selected: bool) -> El {
    entry_tile(state, kit, "library", entry, selected, false)
}

/// [`entry_card`], as a wide still when `wide`.
fn entry_tile(
    state: &State,
    kit: &Kit,
    row: &str,
    entry: &Entry,
    selected: bool,
    wide: bool,
) -> El {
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
    tile(
        state,
        kit,
        row,
        entry.first(),
        entry.title(),
        caption,
        selected,
        wide,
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
