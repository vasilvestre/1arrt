//! How the streaming layout shows a title and opens it, shared by Home, Library and the
//! title pages: the rotating hero and its clip, the wide tiles that open on hover, and
//! going to a title's own page. The pages sit on top of this; it knows none of them.

use crate::catalog::{self, Entry};
use crate::components::{self, media_card};
use crate::theme::tokens;
use crate::{ItemDetails, LibraryItem, State, format_time, i18n};
use rune::El;
use rune_kit::Kit;

/// Whether the streaming layout is on: full bleed, hero, wide stills.
pub fn streaming(state: &State) -> bool {
    state.ui_layout == "Streaming"
}

/// Whether Library shows its streaming face: a hero and rows by decade, edge to edge. A
/// search or a bulk selection wants the plain grid, where every match sits in view.
pub fn browsing(state: &State) -> bool {
    streaming(state)
        && state.library_loaded
        && state.library_query.text.trim().is_empty()
        && !state.library_selecting
}

/// Add or remove an item from the bulk selection. Selecting a series card selects
/// every episode of it.
pub fn toggle_selection(state: &mut State, id: &str) {
    let ids: Vec<String> = match catalog::series_of(&state.library, id) {
        Some(series) => series.episodes.iter().map(|e| e.id.clone()).collect(),
        None => vec![id.to_string()],
    };
    if state.selected_items.iter().any(|selected| selected == id) {
        state
            .selected_items
            .retain(|selected| !ids.contains(selected));
    } else {
        state.selected_items.extend(ids);
    }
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

/// The titles the hero rotates through: on Home and Library those whose backdrop loads (or
/// is still loading), of Library's chosen kind; on a title's page, that title alone.
fn heroes(state: &State) -> Vec<&LibraryItem> {
    use crate::Screen;
    match state.screen {
        Screen::Home | Screen::Library => {
            let kind = if state.screen == Screen::Library {
                state.library_filter.as_str()
            } else {
                "All"
            };
            let of_kind = |item: &LibraryItem| catalog::matches_kind(&Entry::Item(item), kind);
            catalog::heroes(&state.library, &state.latest, of_kind, |item| {
                state.backdrop(item).is_some()
            })
        }
        Screen::ItemDetail | Screen::Seasons => state
            .selected_item
            .as_deref()
            .and_then(|id| state.library.iter().find(|item| item.id == id))
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether this screen shows a hero now: the streaming layout's Home, Library while it is
/// browsed rather than searched, and a title's page.
fn shows_hero(state: &State) -> bool {
    use crate::Screen;
    streaming(state)
        && match state.screen {
            Screen::Home | Screen::ItemDetail | Screen::Seasons => true,
            Screen::Library => browsing(state),
            _ => false,
        }
}

/// The rotating hero of Home and Library, and the ambient wash it casts on the page behind
/// it (pin that first). `None` when no title has a picture.
pub fn showcase(state: &State, kit: &Kit) -> Option<(El, El)> {
    let heroes = heroes(state);
    let item = heroes.get(state.hero_at % heroes.len().max(1))?;
    Some((
        components::ambient(kit, state.wash(item).as_ref(), &item.id),
        hero(state, kit, item, heroes.len()),
    ))
}

/// The silent clip playing in the hero of `item`, if any.
pub fn hero_clip<'a>(state: &'a State, item: &LibraryItem) -> Option<&'a rune::Player> {
    state
        .hero_clip
        .as_ref()
        .filter(|(shown, _)| *shown == item.id)
        .map(|(_, clip)| clip)
}

/// How long a hero title stays: with its clip playing, long enough to see the clip through.
const HERO_STILL_SECONDS: f64 = 10.0;
const HERO_CLIP_SECONDS: f64 = 24.0;
/// How long the hero's still shows before its clip starts.
const HERO_CLIP_AFTER: f64 = 3.0;

/// Move the hero along on its own: start the shown title's clip after a moment, and turn
/// to the next title once it has had its time. Stops the clip when the hero goes.
pub fn poll_hero(state: &mut State, clock: f64, tx: &mut rune::Tx) -> bool {
    if !shows_hero(state) {
        state.hero_since = 0.0;
        state.hero_next = 0.0;
        return state.hero_clip.take().is_some();
    }
    // Clips that keep the page below its frame rate go for the rest of the visit: the stills
    // stay, and the page stays smooth.
    let playing = [&state.hero_clip, &state.tile_clip]
        .into_iter()
        .flatten()
        .any(|(_, clip)| clip.state() == rune::PlayerState::Playing);
    if clip_pace::struggling(playing) {
        state.clips_off = true;
        clip_pace::announce();
        state.tile_clip = None;
        state.hero_clip = None;
        return true;
    }
    // A card's clip plays alone: every playing clip costs a video upload and a full repaint
    // per frame. The hero waits, its title included, until the card closes.
    if state.tile_clip.is_some() {
        return state.hero_clip.take().is_some();
    }
    // `poll` runs on every animated frame; the hero only needs a look twice a second.
    if clock < state.hero_next {
        return false;
    }
    state.hero_next = clock + 0.5;
    let Some((id, count)) = ({
        let heroes = heroes(state);
        heroes
            .get(state.hero_at % heroes.len().max(1))
            .map(|item| (item.id.clone(), heroes.len()))
    }) else {
        return false;
    };
    tx.wake_after(std::time::Duration::from_millis(500));
    // Another title took the hero (a new page, another kind): its clock starts over.
    if state
        .hero_clip
        .as_ref()
        .is_some_and(|(shown, _)| *shown != id)
    {
        state.hero_clip = None;
        state.hero_since = 0.0;
    }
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
        state.hero_clip = start_clip(state, &id, &id);
        return state.hero_clip.is_some();
    }
    // The clip's waker redraws when it starts playing.
    false
}

/// How long the page rests after a scroll before clips play again.
const CLIP_REST: f64 = 0.3;
/// How far the page may scroll before the hero, mostly out of view, stops its clip.
const HERO_IN_VIEW: f32 = 300.0;

thread_local! {
    /// The page's scroll offset, as its scroll view last reported it.
    static PAGE_Y: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

/// Record the page's scroll offset. Give it to the page's scroll view's `on_scroll_offset`.
pub fn page_scrolled(at: rune::ScrollPos) {
    PAGE_Y.set(at.offset[1]);
}

/// Hold the clips still while the page scrolls. Uploading a clip's frame stalls on the GPU
/// while the page redraws under a scroll, 20 to 50 ms a frame on an integrated GPU, so a
/// scroll with a clip playing stutters. They play again once the page rests, the hero's only
/// while it is mostly in view.
/// Whether the page left its top or came back to it, which the Watch bar shows.
pub fn poll_clips(state: &mut State, clock: f64, tx: &mut rune::Tx) -> bool {
    let y = PAGE_Y.get();
    let crossed = (y > 0.0) != (state.page_y > 0.0);
    if y != state.page_y {
        state.page_y = y;
        state.page_moved_at = clock;
    }
    state.page_resting = clock - state.page_moved_at >= CLIP_REST;
    if !state.page_resting {
        tx.wake_after(std::time::Duration::from_secs_f64(CLIP_REST));
    }
    let hero_shown = y < HERO_IN_VIEW;
    for (clip, play) in [
        (&state.hero_clip, state.page_resting && hero_shown),
        (&state.tile_clip, state.page_resting),
    ] {
        let Some((_, clip)) = clip else { continue };
        match clip.state() {
            rune::PlayerState::Playing if !play => clip.pause(),
            rune::PlayerState::Ready | rune::PlayerState::Loading if play => clip.play(),
            _ => {}
        }
    }
    crossed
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
    let clip = hero_clip(state, item);
    let backdrop = state.backdrop(item);
    let logo = state.logo(item);
    let (play, info) = (t("Play"), format!("ⓘ  {}", t("More info")));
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
pub(crate) fn tile(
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
                s.tile_clip = start_clip(s, &key, &hover_id);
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

/// Start `id`'s silent preview clip ([`catalog::Picture::Preview`]) for the tile `key`.
/// Browsers only: native builds have
/// no video backend here. The server cuts the clip on first request, so the still stays
/// until the clip plays.
#[cfg(target_arch = "wasm32")]
fn start_clip(state: &State, key: &str, id: &str) -> Option<(String, rune::Player)> {
    // Not mid-scroll either: opening a clip starts a video decoder, which stalls the GPU the
    // scroll is drawing on. The hero asks again on its next look; a card, when hovered again.
    if state.clips_off || !state.page_resting {
        return None;
    }
    // A clip runs as a pull-driven surface, which forces a full view rebuild on every one of its
    // frames. While the page paints on the CPU canvas that rebuild is what makes Home stutter, so
    // the clip waits for a GPU device, and a page that never gets one keeps its still.
    rune::gpu_ready_instant()?;
    // The player takes only absolute URLs: resolve against the page, as images do.
    let location = web_sys::window()?.location();
    let page = location.pathname().ok()?;
    let dir = &page[..=page.rfind('/')?];
    let origin = location.origin().ok()?;
    let clip = rune::Player::url(format!(
        "{origin}{dir}{}",
        state.pictures.url(id, catalog::Picture::Preview)
    ));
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
fn start_clip(_: &State, _: &str, _: &str) -> Option<(String, rune::Player)> {
    None
}

/// The card for a library entry: a movie opens its page, a series its episode list.
pub fn entry_card(state: &State, kit: &Kit, entry: &Entry, selected: bool) -> El {
    entry_tile(state, kit, "library", entry, selected, false)
}

/// [`entry_card`], as a wide still when `wide`.
pub fn entry_tile(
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
                toggle_selection(s, &id);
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

/// Whether the page keeps its frame rate while clips play. Every playing clip redraws the
/// whole page for each of its frames, which a weak GPU on a large screen cannot do at 60 Hz;
/// such a page drops its clips rather than stutter.
#[cfg(target_arch = "wasm32")]
mod clip_pace {
    use std::cell::{Cell, OnceCell};
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;

    /// A frame further apart than this from the last one is late: at 60 Hz they come every
    /// 16.7 ms.
    const LATE_MS: f64 = 25.0;
    /// Late frames, less the ones on time, before the clips are judged too costly: about two
    /// seconds at the frame rate a struggling page keeps.
    const GIVE_UP: i32 = 24;

    thread_local! {
        static WATCHING: Cell<bool> = const { Cell::new(false) };
        static RUNNING: Cell<bool> = const { Cell::new(false) };
        static LAST: Cell<f64> = const { Cell::new(f64::NAN) };
        static LATE: Cell<i32> = const { Cell::new(0) };
        /// Made once and kept: a callback cannot be dropped while it runs.
        static TICK: OnceCell<Closure<dyn FnMut(f64)>> = const { OnceCell::new() };
    }

    /// Times the page's frames while `playing`; whether they keep coming late.
    pub fn struggling(playing: bool) -> bool {
        WATCHING.set(playing);
        if !playing {
            LATE.set(0);
            return false;
        }
        if !RUNNING.replace(true) {
            LAST.set(f64::NAN);
            request();
        }
        LATE.get() >= GIVE_UP
    }

    pub fn announce() {
        web_sys::console::warn_1(
            &"onerarrt: preview clips stopped: this screen cannot draw them at 60 fps".into(),
        );
    }

    fn request() {
        TICK.with(|tick| {
            let tick = tick.get_or_init(|| Closure::new(frame));
            if let Some(window) = web_sys::window() {
                let _ = window.request_animation_frame(tick.as_ref().unchecked_ref());
            }
        });
    }

    fn frame(now: f64) {
        if !WATCHING.get() {
            RUNNING.set(false);
            return;
        }
        let gap = now - LAST.replace(now);
        if gap.is_finite() {
            LATE.set(if gap > LATE_MS {
                LATE.get() + 1
            } else {
                (LATE.get() - 1).max(0)
            });
        }
        request();
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod clip_pace {
    pub fn struggling(_: bool) -> bool {
        false
    }

    pub fn announce() {}
}
