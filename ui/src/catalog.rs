//! What a viewer browses: the flat file list from `/api/v1/items` grouped into
//! movies and series, plus the Continue watching and Next up shelves.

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

/// The poster the server finds for `item`. Episodes of one series share it, so it is asked
/// through the series' first episode and the series is looked up once.
pub fn poster_of(items: &[LibraryItem], item: &LibraryItem) -> String {
    let id = series_of(items, &item.id).map_or(&item.id, |series| &series.episodes[0].id);
    format!("api/v1/items/{id}/poster")
}

/// The backdrop the server finds for `item`, for a hero banner. Same sharing rule as
/// [`poster_of`].
pub fn backdrop_of(items: &[LibraryItem], item: &LibraryItem) -> String {
    let id = series_of(items, &item.id).map_or(&item.id, |series| &series.episodes[0].id);
    format!("api/v1/items/{id}/backdrop")
}

pub mod backdrop {
    //! Backdrops painted in the canvas, for the hero banner: text and a scrim sit on top of them,
    //! which a `web_image` (a DOM layer above the canvas) cannot allow.
    //!
    //! A render cache, not app state: the view asks for a URL's pixels and this module keeps that
    //! one picture loaded. Only one hero shows at a time, so only the last URL asked for is held.

    use rune::{Image, ImageCache, Pixels, Waker};
    use std::cell::RefCell;

    thread_local! {
        static IMAGES: RefCell<Option<ImageCache>> = const { RefCell::new(None) };
        static SHOWN: RefCell<Option<(String, Image)>> = const { RefCell::new(None) };
    }

    /// Start the cache. Call from `AppSpec::setup`: the waker redraws when a picture arrives.
    pub fn setup(waker: Waker) {
        IMAGES.with(|images| *images.borrow_mut() = Some(ImageCache::new(waker)));
    }

    /// The picture at `url`, pending (blank) until it arrives. `None` before [`setup`], as in
    /// headless tests, where the hero keeps its placeholder.
    pub fn pixels(url: &str) -> Option<Pixels> {
        IMAGES.with(|images| {
            let images = images.borrow();
            let images = images.as_ref()?;
            SHOWN.with(|shown| {
                let mut shown = shown.borrow_mut();
                if shown.as_ref().is_none_or(|(held, _)| held != url) {
                    // ponytail: 1280 pt at 2x covers a full-width hero on a large screen.
                    *shown = Some((url.to_string(), images.url(url, 1280.0, 2.0)));
                }
                shown.as_ref().map(|(_, image)| image.pixels().clone())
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
