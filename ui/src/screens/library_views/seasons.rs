//! The series page: every episode on disk, by season, with what was watched.

use crate::catalog::{self, Series};
use crate::screens::detail::{back_button, mark_watched, play_buttons, poster};
use crate::{LibraryItem, State, components, format_time};
use rune::{Cx, El, TextStyle, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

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
                "Series not found",
                "It may have been removed by the last scan.",
            ));
    };

    let total = series.episodes.len();
    let done = series.watched();
    let mut actions = row().gap(8.0).items_center();
    if let Some(next) = series.next_up() {
        actions = actions.child(play_buttons(kit, next)).child(
            text(next.episode_label())
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );
    }
    let all: Vec<String> = series.episodes.iter().map(|e| e.id.clone()).collect();
    let all_watched = done == total;
    actions = actions.child(
        Button::new(if all_watched {
            "Mark all unwatched"
        } else {
            "Mark all watched"
        })
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State| mark_watched(s, &all, !all_watched))
        .build(kit),
    );

    let header = col()
        .grow(1.0)
        .gap(20.0)
        .child(
            col()
                .gap(4.0)
                .child(
                    text(series.name.clone())
                        .font(TextStyle::new(28.0, 600.0).lh(36.0))
                        .color(kit.c.text_base),
                )
                .child(
                    text(format!("{total} episodes · {done} watched"))
                        .font(kit.ty.body)
                        .color(kit.c.text_muted),
                ),
        )
        .child(actions);
    let mut page = col()
        .w_full()
        .gap(24.0)
        .child(back_button(state, kit))
        .child(
            row()
                .w_full()
                .gap(32.0)
                .child(poster(kit, &series.name, state.poster(series.episodes[0])))
                .child(header),
        );
    for season in series.seasons() {
        page = page.child(season_block(state, kit, &series, season));
    }
    page
}

fn season_block(state: &State, kit: &Kit, series: &Series, season: i64) -> El {
    let episodes: Vec<&LibraryItem> = series
        .episodes
        .iter()
        .copied()
        .filter(|e| e.season_number() == season)
        .collect();
    let mut list = col()
        .w_full()
        .radius(kit.radius.lg)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted);
    for (index, episode) in episodes.iter().enumerate() {
        if index > 0 {
            list = list.child(components::divider(kit));
        }
        list = list.child(episode_row(state, kit, episode));
    }
    col()
        .w_full()
        .gap(12.0)
        .child(components::section_title(kit, &format!("Season {season}")))
        .child(list)
}

/// One episode: pressing the row plays it (resuming when started); the button on the
/// right flips its watched state.
fn episode_row(_state: &State, kit: &Kit, episode: &LibraryItem) -> El {
    let status = if episode.watched {
        "Watched".to_string()
    } else if episode.in_progress() {
        format!("Resume at {}", format_time(episode.resume_seconds))
    } else {
        String::new()
    };
    let number = episode
        .episode
        .map_or_else(|| "·".to_string(), |n| n.to_string());
    let id = episode.id.clone();
    let ids = vec![episode.id.clone()];
    let watched = episode.watched;
    row()
        .w_full()
        .gap(16.0)
        .px(16.0)
        .py(12.0)
        .items_center()
        .role("button")
        .label(format!("Play {}", episode.episode_label()))
        .on_press(move |s: &mut State| crate::screens::player::open(s, id.clone()))
        .child(
            text(number)
                .font(kit.ty.body_medium)
                .color(kit.c.text_muted)
                .w(32.0),
        )
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(
                    text(episode.episode_title().to_string())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base)
                        .truncate(),
                )
                .child(text(status).font(kit.ty.small).color(kit.c.text_muted)),
        )
        .child(
            Button::new(if watched {
                "Mark unwatched"
            } else {
                "Mark watched"
            })
            .variant(ButtonVariant::GhostMuted)
            .on_press(move |s: &mut State| mark_watched(s, &ids, !watched))
            .build(kit),
        )
}
