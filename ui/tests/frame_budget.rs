//! The streaming pages' work per frame must not grow with the library. A frame that regroups
//! the library (as Home's hero once did, on every frame) drops a large library below 60 fps.
//!
//! Work is counted as heap allocations on this thread, which is exact on any machine, where
//! timings on a shared CI runner are not. Each check runs the page on the demo library's shape
//! and on one eight times larger.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use onerarrt_ui::{LibraryItem, Screen, State, poll, view};
use rune::text::TextSystem;
use rune::{Env, Runtime};

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|n| n.set(n.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// Heap allocations `f` makes on this thread.
fn allocations(f: impl FnOnce()) -> u64 {
    let before = ALLOCATIONS.with(Cell::get);
    f();
    ALLOCATIONS.with(Cell::get) - before
}

fn item(
    id: String,
    kind: &str,
    season: Option<i64>,
    episode: Option<i64>,
    path: String,
) -> LibraryItem {
    LibraryItem {
        title: id.clone(),
        id,
        kind: kind.into(),
        year: Some(2001),
        size: 1,
        monitor_mode: "all".into(),
        path,
        season,
        episode,
        ..Default::default()
    }
}

/// The demo library's shape, `scale` times over: 51 movies, 10 series of 27 episodes and 5
/// anime of 24 each time. Every show has an episode in progress, for Home's rows.
fn library(scale: usize) -> Vec<LibraryItem> {
    let mut items = Vec::new();
    for i in 0..51 * scale {
        items.push(item(
            format!("m{i}"),
            "movie",
            None,
            None,
            format!("/movies/M{i} (2001)/m.mkv"),
        ));
    }
    for (kind, shows, eps) in [("series", 10 * scale, 27), ("anime", 5 * scale, 24)] {
        for s in 0..shows {
            for e in 0..eps {
                let mut episode = item(
                    format!("{kind}{s}e{e}"),
                    kind,
                    Some(1 + e as i64 / 12),
                    Some(1 + e as i64 % 12),
                    format!("/{kind}/Show {s}/Season 1/Show {s} S01E{e:02}.mkv"),
                );
                episode.watched = e < 3;
                episode.resume_seconds = if e == 3 { 300.0 } else { 0.0 };
                items.push(episode);
            }
        }
    }
    items
}

/// What one page costs, in allocations: per painted frame, per `poll` (which runs every
/// animated frame) and per commit (a tile opening under the pointer).
#[derive(Debug)]
struct Work {
    paint: u64,
    poll: u64,
    commit: u64,
}

/// [`Work`] on `page` with the library `scale` times over, over ten seconds at 60 Hz.
fn work(page: Screen, scale: usize) -> Work {
    let mut state = State::default();
    state.ui_layout = "Streaming".into();
    state.screen = page;
    state.library_filter = "All".into();
    state.caps.tmdb = true;
    state.library_loaded = true;
    state.library = library(scale);
    state.pictures = state.library[..].into();
    state.latest = state.library.iter().rev().take(20).cloned().collect();
    let text = TextSystem::new(&[], ("Inter", "ui-monospace"));
    let mut rt = Runtime::with_text(state, view, (1440.0, 900.0), Env::new(true, 1.0), text);
    // Settle: first layouts.
    for _ in 0..120 {
        rt.frame(1.0 / 60.0);
    }
    let frames: u32 = 600;
    let paint = allocations(|| {
        for _ in 0..frames {
            rt.frame(1.0 / 60.0);
        }
    });
    // The headless runtime runs no `poll`: drive it on the same clock, as the app's loop does.
    let mut polled = 0;
    rt.update(|s: &mut State, tx| {
        polled = allocations(|| {
            for frame in 0..frames {
                poll(s, 2.0 + f64::from(frame) / 60.0, tx);
            }
        });
    });
    let commits: u64 = 10;
    let commit = allocations(|| {
        for round in 0..commits {
            rt.update(move |s: &mut State, _| {
                s.open_tile = (round % 2 == 0).then(|| format!("Movies:m{round}"));
            });
            rt.frame(1.0 / 60.0);
        }
    });
    Work {
        paint: paint / u64::from(frames),
        poll: polled / u64::from(frames),
        commit: commit / commits,
    }
}

/// Allocations a page may make on the demo library: about twice what it made when the budget
/// was set. Past it, find what grew before raising it.
const BUDGET: Work = Work {
    paint: 50,
    poll: 250,
    commit: 25_000,
};

#[test]
fn frames_do_not_grow_with_the_library() {
    for page in [Screen::Home, Screen::Library] {
        let small = work(page, 1);
        let big = work(page, 8);
        println!("{page:?}: {small:?} on the demo library, {big:?} on eight times it");
        assert!(
            small.paint <= BUDGET.paint
                && small.poll <= BUDGET.poll
                && small.commit <= BUDGET.commit,
            "{page:?} is over budget: {small:?}, budget {BUDGET:?}"
        );
        // A painted frame does no library work at all.
        assert!(
            big.paint <= small.paint + 8,
            "{page:?} paints more on a larger library: {small:?} -> {big:?}"
        );
        // `poll` and a commit may read the library once (eight times the work), never once per
        // title: that is 64 times, and what Home's hero once did on every frame.
        for (what, small, big) in [
            ("poll", small.poll, big.poll),
            ("commit", small.commit, big.commit),
        ] {
            assert!(
                big <= small * 12,
                "{page:?} {what} grows faster than the library: {small} -> {big} allocations"
            );
        }
    }
}
