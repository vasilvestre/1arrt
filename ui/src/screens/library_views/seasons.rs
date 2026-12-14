//! The series page: every episode by season, with its name, its synopsis and
//! whether a file is on disk.

use crate::catalog::{self, Series};
use crate::screens::detail::{back_button, banner, mark_watched, play_buttons, poster};
use crate::screens::titles;
use crate::theme::tokens;
use crate::{EpisodeInfo, LibraryItem, SeasonInfo, State, components, format_time, i18n};
use rune::{Cx, El, SurfaceFit, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};
use serde_json::json;

const STILL_W: f32 = 112.0;

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let series = state
        .selected_item
        .as_deref()
        .and_then(|id| catalog::series_of(&state.library, id));
    let Some(series) = series else {
        return col()
            .gap(16.0)
            .child(back_button(state, kit))
            .child(components::empty_state(
                kit,
                &i18n::t(state.lang, "Series not found"),
                &i18n::t(state.lang, "It may have been removed by the last scan."),
            ));
    };

    let total = series.episodes.len();
    let done = series.watched();
    let lang = state.lang;
    let missing = episode_count(state).saturating_sub(
        state
            .series_episodes
            .iter()
            .flat_map(|s| &s.episodes)
            .filter(|e| e.on_disk)
            .count(),
    );
    let mut actions = row().gap(8.0).items_center();
    if let Some(next) = series.next_up() {
        actions = actions.child(play_buttons(state, kit, next)).child(
            text(next.episode_label())
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );
    }
    let all: Vec<String> = series.episodes.iter().map(|e| e.id.clone()).collect();
    let all_watched = done == total;
    actions = actions.child(
        Button::new(i18n::t(
            lang,
            if all_watched {
                "Mark all unwatched"
            } else {
                "Mark all watched"
            },
        ))
        .variant(ButtonVariant::Ghost)
        .on_press({
            let all = all.clone();
            move |s: &mut State| mark_watched(s, &all, !all_watched)
        })
        .build(kit),
    );

    let summary = summary_line(lang, total, episode_count(state), done, missing);
    let series_title = state
        .series_title
        .clone()
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| series.name.clone());
    let mut header_col = col()
        .gap(4.0)
        .child(
            text(series_title.clone())
                .font(TextStyle::new(28.0, 600.0).lh(36.0))
                .color(kit.c.text_base)
                .wrap(),
        )
        .child(
            text(summary.clone())
                .font(kit.ty.body)
                .color(kit.c.text_muted),
        );
    let mut labels: Vec<El> = state
        .details
        .as_ref()
        .map(|details| {
            details
                .genres
                .iter()
                .map(|genre| components::chip(kit, genre.clone()))
                .collect()
        })
        .unwrap_or_default();
    if let Some(status) = state
        .details
        .as_ref()
        .and_then(|d| d.status.as_deref())
        .filter(|status| !status.is_empty())
    {
        labels.insert(0, components::chip(kit, i18n::t(lang, status)));
    }
    if !labels.is_empty() {
        header_col = header_col.child(row().flex_wrap().gap(8.0).children(labels));
    }
    if let Some(overview) = state.details.as_ref().and_then(|d| d.overview.as_deref()) {
        header_col = header_col.child(
            text(overview.to_string())
                .font(kit.ty.body)
                .color(kit.c.text_muted)
                .wrap(),
        );
    }
    let streaming = titles::streaming(state);
    let mut page = if streaming {
        // The page's own episode, as opened: its pictures are the series', its clip its own.
        let shown = state
            .selected_item
            .as_deref()
            .and_then(|id| series.episodes.iter().find(|e| e.id == id))
            .copied()
            .unwrap_or(series.episodes[0]);
        let play = series.next_up().unwrap_or(series.episodes[0]);
        let facts = match series.next_up() {
            Some(next) => format!("{summary} · {}", next.episode_label()),
            None => summary,
        };
        col()
            .w_full()
            .gap(24.0)
            .child(components::ambient(
                kit,
                state.backdrop(shown).as_ref(),
                &shown.id,
            ))
            .child(
                back_button(state, kit)
                    .px(tokens::PAGE_GUTTER)
                    .pt(tokens::SPACE_2),
            )
            .child(banner(state, kit, shown, &series_title, &facts, play, all))
    } else {
        let header = col().grow(1.0).gap(20.0).child(header_col).child(actions);
        col()
            .w_full()
            .gap(24.0)
            .child(back_button(state, kit))
            .child(
                row()
                    .w_full()
                    .gap(32.0)
                    .child(poster(kit, &series.name, state.poster(series.episodes[0])))
                    .child(header),
            )
    };
    let gutter = if streaming { tokens::PAGE_GUTTER } else { 0.0 };

    let mut seasons = series.seasons();
    for season in &state.series_episodes {
        if !seasons.contains(&season.season_number) {
            seasons.push(season.season_number);
        }
    }
    seasons.sort_unstable();
    if state.series_episodes.is_empty() && state.caps.tmdb {
        return page.child(loading_seasons(kit).px(gutter));
    }
    for season in seasons {
        page = page.child(season_block(state, kit, &series, season).px(gutter));
    }
    if streaming {
        page = page.child(el().h(tokens::SPACE_4 * 2.0));
    }
    page
}

/// How many episodes TMDB lists for the open series.
fn episode_count(state: &State) -> usize {
    state.series_episodes.iter().map(|s| s.episodes.len()).sum()
}

/// One line for a non-technical reader: how big the show is, what is here, what is not.
fn summary_line(
    lang: i18n::Lang,
    on_disk: usize,
    known: usize,
    watched: usize,
    missing: usize,
) -> String {
    let count = |key: &str, n: usize| i18n::t(lang, key).replace("{n}", &n.to_string());
    let known = known.max(on_disk);
    let mut parts = vec![i18n::episodes(lang, known)];
    if on_disk > 0 {
        parts.push(count("{n} in your library", on_disk));
    }
    if watched > 0 {
        parts.push(count("{n} watched", watched));
    }
    if missing > 0 {
        parts.push(count("{n} missing", missing));
    }
    parts.join(" · ")
}

/// Whether a season name only repeats the number, in any of the UI languages.
fn generic_season_name(name: &str, season: i64) -> bool {
    let name = name.trim().to_ascii_lowercase();
    ["season", "saison", "temporada", "staffel"]
        .iter()
        .any(|prefix| name == format!("{prefix} {season}"))
}

fn season_info(state: &State, season: i64) -> Option<&SeasonInfo> {
    state
        .series_episodes
        .iter()
        .find(|s| s.season_number == season)
}

/// Episode rows take a TMDB round trip per season; hold their shape until they land.
fn loading_seasons(kit: &Kit) -> El {
    let mut list = col().w_full().gap(12.0);
    for i in 0..4 {
        list = list.child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .key(format!("season-loading-{i}"))
                .child(components::skeleton(kit, STILL_W, STILL_W * 9.0 / 16.0))
                .child(components::skeleton_lines(kit, 2)),
        );
    }
    list
}

fn season_block(state: &State, kit: &Kit, series: &Series, season: i64) -> El {
    let info = season_info(state, season);
    let mut rows: Vec<El> = Vec::new();

    if let Some(info) = info {
        for episode in &info.episodes {
            rows.push(tmdb_episode_row(state, kit, series, season, episode));
        }
    }
    // Episodes found on disk that TMDB did not list, so a file never disappears from the page.
    for episode in series
        .episodes
        .iter()
        .filter(|e| e.season_number() == season)
    {
        let known = info.is_some_and(|info| {
            info.episodes
                .iter()
                .any(|e| e.episode_number == episode.episode.unwrap_or(-1))
        });
        if !known {
            rows.push(disk_only_row(state, kit, episode));
        }
    }

    let mut list = col()
        .w_full()
        .radius(kit.radius.lg)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted);
    for (index, row_el) in rows.into_iter().enumerate() {
        if index > 0 {
            list = list.child(components::divider(kit));
        }
        list = list.child(row_el);
    }

    let lang = state.lang;
    let title_text = match info.and_then(|i| i.name.as_deref()) {
        Some(name) if !generic_season_name(name, season) => name.to_string(),
        _ => i18n::t(lang, "Season {n}").replace("{n}", &season.to_string()),
    };
    let mut title = row()
        .gap(8.0)
        .items_center()
        .child(components::section_title(kit, &title_text));
    let missing = info
        .map(|i| i.episodes.iter().filter(|e| !e.on_disk).count())
        .unwrap_or(0);
    if missing > 0 && state.caps.arr {
        let body = json!({
            "title": series.name,
            "kind": "series",
            "season": season,
        })
        .to_string();
        title = title.child(
            Button::new(i18n::t(lang, "Request {n} missing").replace("{n}", &missing.to_string()))
                .variant(ButtonVariant::Ghost)
                .on_press(move |_: &mut State| crate::screens::library::request(body.clone()))
                .build(kit),
        );
    }
    let mut block = col().w_full().gap(12.0).child(title);
    if let Some(overview) = info.and_then(|i| i.overview.as_deref()) {
        block = block.child(
            text(overview.to_string())
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .wrap(),
        );
    }
    block.child(list)
}

/// An episode as TMDB describes it, played when a file exists and requestable otherwise.
fn tmdb_episode_row(
    state: &State,
    kit: &Kit,
    series: &Series,
    season: i64,
    episode: &EpisodeInfo,
) -> El {
    let file = series.episodes.iter().find(|item| {
        item.season_number() == season && item.episode == Some(episode.episode_number)
    });
    let lang = state.lang;
    let title = if episode.name.is_empty() {
        i18n::t(lang, "Episode {n}").replace("{n}", &episode.episode_number.to_string())
    } else {
        episode.name.clone()
    };

    let mut meta: Vec<String> = Vec::new();
    if let Some(date) = &episode.air_date {
        meta.push(crate::date_label(date));
    }
    if let Some(runtime) = episode.runtime_minutes {
        meta.push(format!("{runtime} min"));
    }
    if let Some(vote) = episode.vote_average.filter(|vote| *vote > 0.0) {
        meta.push(format!("{vote:.1} / 10"));
    }
    if let Some(size) = episode.size {
        meta.push(crate::format_size(size));
    }
    match file {
        Some(item) if item.watched => meta.push(i18n::t(lang, "Watched")),
        Some(item) if item.in_progress() => meta
            .push(i18n::t(lang, "Resume at {t}").replace("{t}", &format_time(item.resume_seconds))),
        Some(_) => {}
        None => meta.push(i18n::t(lang, "No file yet")),
    }

    let mut body = col().grow(1.0).min_w(0.0).gap(2.0).child(
        text(title.clone())
            .font(kit.ty.body_medium)
            .color(if file.is_some() {
                kit.c.text_base
            } else {
                kit.c.text_muted
            })
            .truncate(),
    );
    if !meta.is_empty() {
        body = body.child(
            text(meta.join(" · "))
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .truncate(),
        );
    }
    if let Some(overview) = episode.overview.as_deref().filter(|o| !o.is_empty()) {
        body = body.child(
            text(overview.to_string())
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_faint)
                .truncate(),
        );
    }

    let mut list_row = row()
        .w_full()
        .gap(16.0)
        .px(16.0)
        .py(12.0)
        .items_center()
        .child(still(
            kit,
            episode.episode_number,
            episode.still_url.clone(),
        ))
        .child(
            text(episode.episode_number.to_string())
                .font(kit.ty.body_medium)
                .color(kit.c.text_muted)
                .w(28.0),
        )
        .child(body);

    match file {
        Some(item) => {
            let detail_id = item.id.clone();
            let details_id = item.id.clone();
            let play_id = item.id.clone();
            let ids = vec![item.id.clone()];
            let watched = item.watched;
            // The row opens the episode page; the buttons stay the fast paths.
            list_row = list_row
                .role("button")
                .label(format!("Details for {title}"))
                .on_press(move |s: &mut State| {
                    crate::screens::titles::open_episode(s, detail_id.clone())
                })
                .child(
                    Button::new(i18n::t(lang, "Details"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| {
                            crate::screens::titles::open_episode(s, details_id.clone())
                        })
                        .build(kit),
                )
                .child(
                    Button::new(i18n::t(lang, "Play"))
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut State| {
                            crate::screens::player::open(s, play_id.clone())
                        })
                        .build(kit),
                )
                .child(
                    Button::new(i18n::t(
                        lang,
                        if watched {
                            "Mark unwatched"
                        } else {
                            "Mark watched"
                        },
                    ))
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut State| mark_watched(s, &ids, !watched))
                    .build(kit),
                );
        }
        None => {
            list_row = list_row.child(request_button(
                kit,
                state,
                &series.name,
                season,
                Some(episode.episode_number),
                &i18n::t(lang, "Request"),
            ));
        }
    }
    list_row
}

/// A file the scan found that TMDB did not list for this season.
fn disk_only_row(state: &State, kit: &Kit, episode: &LibraryItem) -> El {
    let lang = state.lang;
    let ids = vec![episode.id.clone()];
    let watched = episode.watched;
    let detail_id = episode.id.clone();
    let details_id = episode.id.clone();
    let play_id = episode.id.clone();
    row()
        .w_full()
        .gap(16.0)
        .px(16.0)
        .py(12.0)
        .items_center()
        .role("button")
        .label(format!("Details for {}", episode.episode_label()))
        .on_press(move |s: &mut State| crate::screens::titles::open_episode(s, detail_id.clone()))
        .child(
            text(
                episode
                    .episode
                    .map_or_else(|| "·".to_string(), |n| n.to_string()),
            )
            .font(kit.ty.body_medium)
            .color(kit.c.text_muted)
            .w(28.0),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(episode.episode_title().to_string())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base)
                        .truncate(),
                )
                .child(
                    text(if watched {
                        i18n::t(lang, "Watched")
                    } else {
                        episode.size_label()
                    })
                    .font(kit.ty.small)
                    .color(kit.c.text_muted),
                ),
        )
        .child(
            Button::new(i18n::t(lang, "Details"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| {
                    crate::screens::titles::open_episode(s, details_id.clone())
                })
                .build(kit),
        )
        .child(
            Button::new(i18n::t(lang, "Play"))
                .variant(ButtonVariant::Submit)
                .on_press(move |s: &mut State| crate::screens::player::open(s, play_id.clone()))
                .build(kit),
        )
        .child(
            Button::new(i18n::t(
                lang,
                if watched {
                    "Mark unwatched"
                } else {
                    "Mark watched"
                },
            ))
            .variant(ButtonVariant::GhostMuted)
            .on_press(move |s: &mut State| mark_watched(s, &ids, !watched))
            .build(kit),
        )
}

fn request_button(
    kit: &Kit,
    state: &State,
    series_name: &str,
    season: i64,
    episode: Option<i64>,
    label: &str,
) -> El {
    if !state.caps.arr {
        return text("Missing").font(kit.ty.small).color(kit.c.text_muted);
    }
    let mut body = json!({
        "title": series_name,
        "kind": "series",
        "season": season,
    });
    if let Some(episode) = episode {
        body["episode"] = json!(episode);
    }
    let body = body.to_string();
    Button::new(label)
        .variant(ButtonVariant::GhostMuted)
        .on_press(move |_: &mut State| crate::screens::library::request(body.clone()))
        .build(kit)
}

/// A 16:9 still for an episode, over its number while it loads or when there is none.
fn still(kit: &Kit, number: i64, url: Option<String>) -> El {
    let mut picture = el()
        .w(STILL_W)
        .h(STILL_W * 9.0 / 16.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_03)
        .border(1.0, kit.c.border_muted)
        .items_center()
        .justify_center()
        .child(
            text(number.to_string())
                .font(TextStyle::new(18.0, 600.0))
                .color(kit.c.text_faint),
        );
    if let Some(url) = url {
        picture = picture.web_image_fit(url, SurfaceFit::Fill);
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::summary_line;
    use crate::i18n::Lang;

    #[test]
    fn summary_counts_what_is_here_and_what_is_not() {
        // TMDB lists 95 episodes, 50 files are on disk, none watched yet.
        assert_eq!(
            summary_line(Lang::En, 50, 145, 0, 95),
            "145 episodes · 50 in your library · 95 missing"
        );
        assert_eq!(
            summary_line(Lang::En, 10, 10, 4, 0),
            "10 episodes · 10 in your library · 4 watched"
        );
        // No TMDB match: only the files exist, so nothing is called missing.
        assert_eq!(
            summary_line(Lang::En, 3, 0, 0, 0),
            "3 episodes · 3 in your library"
        );
    }
}
