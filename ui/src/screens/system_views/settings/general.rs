use super::{ChipAction, chips, group};
use crate::State;
use crate::i18n::Lang;
use rune::{El, col, row};
use rune_kit::{Badge, Callout, Kit};

pub fn view(state: &State, kit: &Kit) -> El {
    let mut page = col()
        .w_full()
        .gap(16.0)
        .child(group(kit, "Interface", "").child(language(state, kit)));
    if state.caps.media {
        page = page.child(group(kit, "Metadata", "").child(metadata(state, kit)));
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
}

pub fn language(state: &State, kit: &Kit) -> El {
    chips(
        kit,
        "Language",
        [Lang::En, Lang::Fr, Lang::Es, Lang::De].map(|lang| {
            let action: ChipAction = Box::new(move |s: &mut State| s.lang = lang);
            (lang.label().to_string(), state.lang == lang, action)
        }),
    )
}

/// Whether posters and title searches work, and how to turn them on.
pub fn metadata(state: &State, kit: &Kit) -> El {
    if state.caps.tmdb {
        Callout::success()
            .title("TMDB is connected")
            .description("Posters, title matching and the Request search are on.")
            .build(kit)
    } else {
        Callout::warning()
            .title("TMDB is not connected")
            .description(
                "Without it there are no posters and no titles to request. Get a free API key at \
                 themoviedb.org, then set tmdb_api_key in config.toml (or the \
                 ONERARRT_TMDB_API_KEY variable) and restart the server.",
            )
            .build(kit)
    }
}
