//! What a viewer browses: the flat file list from `/api/v1/items` grouped into
//! movies and series, plus the Continue watching and Next up shelves.

use std::collections::HashMap;

use crate::LibraryItem;

/// Library categories, matching [`matches_kind`]'s filter names.
pub const KINDS: [&str; 4] = ["Movies", "Series", "Anime", "Music"];

/// The resolution a file name states (`1080p`), as a short badge (`4K`), when it names one.
/// Lives in `model` because a library row's caption reads it; re-exported here
/// for the callers that group by resolution.
pub use crate::model::quality_of;

/// One tile of the library: a single file, or every episode of one series.
pub enum Entry<'a> {
    Item(&'a LibraryItem),
    Series(Series<'a>),
}

impl Entry<'_> {
    pub fn title(&self) -> &str {
        match self {
            Entry::Item(item) => &item.title,
            Entry::Series(series) => &series.display,
        }
    }

    /// The file that stands for this tile: the movie, or the first episode.
    pub fn first(&self) -> &LibraryItem {
        match self {
            Entry::Item(item) => item,
            Entry::Series(series) => series.episodes[0],
        }
    }
}

/// The pictures the server finds for a title through TMDB.
#[derive(Clone, Copy)]
pub enum Picture {
    Poster,
    /// The wide still behind a hero or on a landscape tile.
    Backdrop,
    /// The title treatment, a transparent PNG.
    Logo,
    /// The silent clip a hovered tile or the hero plays. A series' comes from its first
    /// episode, so it never shows past where the viewer is.
    Preview,
}

/// Where the server serves each library title's pictures. Episodes of one series share
/// their series' pictures, asked through its first episode. Build it when the library loads:
/// grouping the library is too slow to redo for every tile on every frame.
#[derive(Default)]
pub struct Pictures {
    /// Each episode's series' first episode, by id.
    heads: HashMap<String, String>,
}

impl From<&[LibraryItem]> for Pictures {
    fn from(items: &[LibraryItem]) -> Self {
        let mut heads = HashMap::new();
        for entry in entries(items) {
            if let Entry::Series(series) = entry {
                let head = &series.episodes[0].id;
                for episode in &series.episodes {
                    heads.insert(episode.id.clone(), head.clone());
                }
            }
        }
        Pictures { heads }
    }
}

impl Pictures {
    /// Where the server serves `picture` for the title `id`.
    pub fn url(&self, id: &str, picture: Picture) -> String {
        let id = self.heads.get(id).map_or(id, String::as_str);
        let name = match picture {
            Picture::Poster => "poster",
            Picture::Backdrop => "backdrop",
            Picture::Logo => "logo",
            Picture::Preview => "preview",
        };
        format!("api/v1/items/{id}/{name}")
    }
}

/// How many titles the hero considers before asking which have a backdrop. Asking loads the
/// backdrop, so asking the whole library would download every one of them.
const HERO_CANDIDATES: usize = 10;

/// Up to five titles for Home's rotating hero: what the viewer is watching, then what comes
/// next, then the newest arrivals (`latest`, newest first), then the rest, each title once.
/// Only titles `wanted` takes (a page's kind) are candidates. `pictured` keeps the ones that
/// have a backdrop to show; only the first [`HERO_CANDIDATES`] candidates are asked. With
/// none pictured, the first candidate shows alone.
pub fn heroes<'a>(
    items: &'a [LibraryItem],
    latest: &'a [LibraryItem],
    wanted: impl Fn(&LibraryItem) -> bool,
    pictured: impl Fn(&LibraryItem) -> bool,
) -> Vec<&'a LibraryItem> {
    let mut candidates: Vec<&LibraryItem> = Vec::new();
    let mut shows: Vec<String> = Vec::new();
    let order = continue_watching(items)
        .into_iter()
        .chain(next_up(items))
        .chain(latest)
        .chain(items);
    for item in order {
        if candidates.len() == HERO_CANDIDATES {
            break;
        }
        if !wanted(item) {
            continue;
        }
        let show = item.series_name().unwrap_or_else(|| item.id.clone());
        if !shows.contains(&show) {
            shows.push(show);
            candidates.push(item);
        }
    }
    let picked: Vec<&LibraryItem> = candidates
        .iter()
        .copied()
        .filter(|item| pictured(item))
        .take(5)
        .collect();
    if picked.is_empty() {
        return candidates.into_iter().take(1).collect();
    }
    picked
}

pub mod backdrop {
    //! Pictures painted in the canvas, for the hero and the page behind it: text and a scrim
    //! sit on them, which a `web_image` (a DOM layer above the canvas) cannot
    //! allow.
    //!
    //! A render cache, not app state: the view asks for a URL's pixels at a size and this module
    //! keeps the last few loaded, enough for the heroes Home rotates through.

    use rune::{Image, ImageCache, Pixels, Waker};
    use std::cell::RefCell;

    /// Pictures held at once: five heroes, each with its backdrop and logo, and some spare.
    const HELD: usize = 16;

    thread_local! {
        static WAKER: RefCell<Option<Waker>> = const { RefCell::new(None) };
        static IMAGES: RefCell<Option<ImageCache>> = const { RefCell::new(None) };
        static SHOWN: RefCell<Vec<(String, u32, Image)>> = const { RefCell::new(Vec::new()) };
    }

    /// Start the cache. Call from `AppSpec::setup`: the waker redraws when a picture arrives.
    pub fn setup(waker: Waker) {
        WAKER.with(|w| *w.borrow_mut() = Some(waker.clone()));
        IMAGES.with(|images| *images.borrow_mut() = Some(ImageCache::new(waker)));
    }

    /// The app's waker from [`setup`], for media that loads behind the view, such as a
    /// tile's preview clip: handed to `Player::set_waker`, it redraws when the clip plays.
    pub fn waker() -> Option<Waker> {
        WAKER.with(|w| w.borrow().clone())
    }

    /// The picture at `url` decoded for a full-width hero, pending (blank) until it arrives.
    /// `None` if it cannot load, and before [`setup`], as in headless tests, where the hero
    /// keeps its placeholder.
    pub fn pixels(url: &str) -> Option<Pixels> {
        // ponytail: 1280 pt at 2x covers a full-width hero on a large screen.
        sized(url, 1280.0, 2.0)
    }

    fn sized(url: &str, width: f32, scale: f32) -> Option<Pixels> {
        let size = (width * scale) as u32;
        IMAGES.with(|images| {
            let images = images.borrow();
            let images = images.as_ref()?;
            SHOWN.with(|shown| {
                let mut shown = shown.borrow_mut();
                let at = shown.iter().position(|(u, s, _)| u == url && *s == size);
                let held = match at {
                    Some(at) => shown.remove(at),
                    None => (url.to_string(), size, images.url(url, width, scale)),
                };
                // A picture that cannot load is no picture: callers fall back to their own.
                let pixels = held.2.error().is_none().then(|| held.2.pixels().clone());
                // Most recent last; the oldest goes once more than `HELD` are asked for.
                shown.push(held);
                if shown.len() > HELD {
                    shown.remove(0);
                }
                pixels
            })
        })
    }
}

/// The episodes of one series, in season and episode order.
pub struct Series<'a> {
    /// The folder the files sit in. Episodes group by it.
    pub name: String,
    /// What the tile shows: the clean title the provider gave when there is one.
    pub display: String,
    pub episodes: Vec<&'a LibraryItem>,
}

impl<'a> Series<'a> {
    /// The episode to play next: the one in progress, else the first unwatched one after
    /// the last watched, else the first unwatched. `None` once everything is watched.
    pub fn next_up(&self) -> Option<&'a LibraryItem> {
        if let Some(started) = self.episodes.iter().find(|e| e.in_progress()) {
            return Some(started);
        }
        let after = self
            .episodes
            .iter()
            .rposition(|e| e.watched)
            .map_or(0, |last| last + 1);
        self.episodes[after..]
            .iter()
            .chain(&self.episodes[..after])
            .find(|e| !e.watched)
            .copied()
    }

    pub fn watched(&self) -> usize {
        self.episodes.iter().filter(|e| e.watched).count()
    }

    /// Whether the viewer has started this series at all.
    pub fn started(&self) -> bool {
        self.episodes.iter().any(|e| e.watched || e.in_progress())
    }

    /// Season numbers in order, each once.
    pub fn seasons(&self) -> Vec<i64> {
        let mut seasons: Vec<i64> = self.episodes.iter().map(|e| e.season_number()).collect();
        seasons.dedup();
        seasons
    }
}

/// Group episodes by series; movies and other files stay single. Sorted by title.
pub fn entries<'a>(items: &'a [LibraryItem]) -> Vec<Entry<'a>> {
    let mut out: Vec<Entry<'a>> = Vec::new();
    for item in items {
        let Some(name) = item.series_name() else {
            out.push(Entry::Item(item));
            continue;
        };
        let existing = out.iter_mut().find_map(|entry| match entry {
            Entry::Series(series) if series.name == name => Some(series),
            _ => None,
        });
        match existing {
            Some(series) => series.episodes.push(item),
            None => out.push(Entry::Series(Series {
                display: series_label(&name, &item.title),
                name,
                episodes: vec![item],
            })),
        }
    }
    for entry in &mut out {
        if let Entry::Series(series) = entry {
            series.display = series_label(&series.name, &series.episodes[0].title);
            series
                .episodes
                .sort_by_key(|e| (e.season_number(), e.episode.unwrap_or(0), e.title.clone()));
        }
    }
    out.sort_by_key(|entry| entry.title().to_lowercase());
    out
}

/// A tile name a person can read: the provider title when it is clean, else the
/// folder the files sit in, which is what the files are called.
fn series_label(folder: &str, title: &str) -> String {
    // `Série · S04E01 · Épisode` carries the show name first.
    let head = title.split(" · ").next().unwrap_or(title).trim();
    if !head.is_empty() && !looks_like_release(head) {
        head.to_string()
    } else {
        folder.to_string()
    }
}

/// Whether a title is a file name (`Show.S01E01.1080p`) rather than a name a
/// person would read (`L'Attaque des Titans`).
fn looks_like_release(title: &str) -> bool {
    if title.contains('.') || quality_of(title).is_some() {
        return true;
    }
    let upper = title.to_ascii_uppercase();
    let bytes = upper.as_bytes();
    (0..bytes.len().saturating_sub(3)).any(|i| {
        if bytes[i] != b'S' || !bytes[i + 1].is_ascii_digit() {
            return false;
        }
        let mut end = i + 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        bytes.get(end) == Some(&b'E') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)
    })
}

/// The series an episode belongs to.
pub fn series_of<'a>(items: &'a [LibraryItem], episode_id: &str) -> Option<Series<'a>> {
    let name = items
        .iter()
        .find(|item| item.id == episode_id)?
        .series_name()?;
    entries(items).into_iter().find_map(|entry| match entry {
        Entry::Series(series) if series.name == name => Some(series),
        _ => None,
    })
}

/// Started but unfinished items, most recently played first.
pub fn continue_watching(items: &[LibraryItem]) -> Vec<&LibraryItem> {
    let mut started: Vec<&LibraryItem> = items.iter().filter(|i| i.in_progress()).collect();
    started.sort_by(|a, b| b.played_at.cmp(&a.played_at));
    started
}

/// For each series the viewer has started, the next episode not yet begun.
pub fn next_up(items: &[LibraryItem]) -> Vec<&LibraryItem> {
    entries(items)
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Series(series) if series.started() => {
                series.next_up().filter(|episode| !episode.in_progress())
            }
            _ => None,
        })
        .collect()
}

/// Case-insensitive match on the title, or the series name for an episode.
pub fn matches_query(entry: &Entry, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty() || entry.title().to_lowercase().contains(&query)
}

/// Whether an entry belongs under a kind filter chip.
pub fn matches_kind(entry: &Entry, filter: &str) -> bool {
    let kind = match entry {
        Entry::Item(item) => item.kind.as_str(),
        Entry::Series(series) => series.episodes[0].kind.as_str(),
    };
    match filter {
        "Movies" => kind.eq_ignore_ascii_case("movie"),
        "Series" => kind.eq_ignore_ascii_case("series"),
        "Anime" => kind.eq_ignore_ascii_case("anime"),
        "Music" => kind.eq_ignore_ascii_case("music"),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn episode(id: &str, season: i64, episode: i64, watched: bool, resume: f64) -> LibraryItem {
        LibraryItem {
            id: id.into(),
            kind: "Series".into(),
            title: format!("Show - S{season:02}E{episode:02} - Title {id}"),
            path: format!("/tv/Show/Season {season:02}/{id}.mkv"),
            season: Some(season),
            episode: Some(episode),
            watched,
            resume_seconds: resume,
            ..Default::default()
        }
    }

    #[test]
    fn heroes_lead_with_what_is_watched_then_show_each_title_once() {
        let movie = |id: &str| LibraryItem {
            id: id.into(),
            kind: "Movie".into(),
            title: id.into(),
            path: format!("/movies/{id}.mkv"),
            ..Default::default()
        };
        let library = vec![
            episode("a1", 1, 1, false, 300.0),
            movie("m1"),
            movie("dark"),
        ];
        let latest = vec![episode("a2", 1, 2, false, 0.0), movie("dark"), movie("m1")];
        let ids = |picked: Vec<&LibraryItem>| -> Vec<String> {
            picked.iter().map(|i| i.id.clone()).collect()
        };
        // The show in progress leads; its newer episode does not repeat it; no backdrop, no hero.
        assert_eq!(
            ids(heroes(&library, &latest, |_| true, |i| i.id != "dark")),
            ["a1", "m1"]
        );
        assert_eq!(ids(heroes(&library, &latest, |_| true, |_| false)), ["a1"]);
    }

    #[test]
    fn heroes_only_count_wanted_titles_towards_the_few_asked() {
        let mut library: Vec<LibraryItem> = (0..20)
            .map(|i| LibraryItem {
                id: format!("m{i}"),
                kind: "Movie".into(),
                ..Default::default()
            })
            .collect();
        library.push(LibraryItem {
            id: "anime".into(),
            kind: "Anime".into(),
            ..Default::default()
        });
        let anime = |i: &LibraryItem| i.kind == "Anime";
        let picked: Vec<&str> = heroes(&library, &[], anime, |_| true)
            .iter()
            .map(|i| i.id.as_str())
            .collect();
        assert_eq!(picked, ["anime"]);
    }

    #[test]
    fn heroes_ask_for_a_few_backdrops_not_the_whole_library() {
        let library: Vec<LibraryItem> = (0..400)
            .map(|i| LibraryItem {
                id: format!("m{i}"),
                kind: "Movie".into(),
                path: format!("/movies/m{i}.mkv"),
                ..Default::default()
            })
            .collect();
        let asked = std::cell::Cell::new(0);
        heroes(
            &library,
            &[],
            |_| true,
            |_| {
                asked.set(asked.get() + 1);
                false
            },
        );
        assert_eq!(asked.get(), HERO_CANDIDATES);
    }

    #[test]
    fn episodes_show_their_series_first_episode_so_nothing_is_spoiled() {
        let library = vec![
            episode("b", 1, 2, false, 0.0),
            episode("a", 1, 1, false, 0.0),
        ];
        assert_eq!(
            Pictures::from(&library[..]).url(&library[0].id, Picture::Preview),
            "api/v1/items/a/preview"
        );
    }

    #[test]
    fn quality_comes_from_the_file_name() {
        assert_eq!(
            quality_of("/movies/Aftersun.2022.2160p.WEB.mkv"),
            Some("4K")
        );
        assert_eq!(quality_of("/tv/Show.S01E01.1080p.WEB.mkv"), Some("1080p"));
        assert_eq!(quality_of("/movies/Alpha (2020)/Alpha.mkv"), None);
        assert!(looks_like_release("Show.S01E01.1080p.WEB"));
        assert!(looks_like_release("Show - S01E01 - Pilot"));
        assert!(!looks_like_release("L'Attaque des Titans"));
        assert!(!looks_like_release("Douze hommes en colère"));
    }

    #[test]
    fn the_tile_label_comes_from_the_localized_episode_title() {
        assert_eq!(
            series_label(
                "Attack on Titan",
                "L'Attaque des Titans · S04E01 · De l'autre côté de la mer"
            ),
            "L'Attaque des Titans"
        );
        assert_eq!(
            series_label("Attack on Titan", "Attack.On.Titan.S04E01.1080p.WEB"),
            "Attack on Titan"
        );
        assert_eq!(series_label("Attack on Titan", ""), "Attack on Titan");
    }

    #[test]
    fn groups_episodes_and_picks_what_to_play_next() {
        let movie = LibraryItem {
            id: "m".into(),
            kind: "Movie".into(),
            title: "Alpha".into(),
            path: "/movies/Alpha (2020)/Alpha.mkv".into(),
            ..Default::default()
        };
        let items = vec![
            episode("e3", 2, 1, false, 0.0),
            movie,
            episode("e1", 1, 1, true, 0.0),
            episode("e2", 1, 2, false, 0.0),
        ];
        let list = entries(&items);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].title(), "Alpha");
        let Entry::Series(show) = &list[1] else {
            panic!("series expected")
        };
        assert_eq!(show.name, "Show");
        // The episode titles are file names here, so the folder names the tile.
        assert_eq!(show.display, "Show");
        assert_eq!(show.seasons(), vec![1, 2]);
        assert_eq!(show.next_up().map(|e| e.id.as_str()), Some("e2"));
        assert_eq!(next_up(&items).len(), 1);
        assert!(continue_watching(&items).is_empty());
        assert_eq!(series_of(&items, "e3").map(|s| s.watched()), Some(1));

        // An episode in progress wins over the next unwatched one and moves to Continue watching.
        let items = vec![
            episode("e1", 1, 1, true, 0.0),
            episode("e2", 1, 2, false, 12.0),
        ];
        assert_eq!(continue_watching(&items).len(), 1);
        assert!(next_up(&items).is_empty());
    }
}
