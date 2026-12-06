//! First-run setup: the few settings a new server needs, one step at a time, with the
//! same forms Settings shows. It opens by itself while no library folder is set.

use super::{Section, general, libraries, playback};
use crate::{Screen, State, i18n};
use rune::{Cx, El, TextStyle, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Welcome,
    Libraries,
    Metadata,
    Languages,
    Downloads,
    Indexers,
    Finish,
}

fn steps(state: &State) -> Vec<Step> {
    let mut steps = vec![Step::Welcome, Step::Libraries];
    if state.caps.media {
        steps.extend([Step::Metadata, Step::Languages]);
    }
    if state.caps.arr {
        steps.extend([Step::Downloads, Step::Indexers]);
    }
    steps.push(Step::Finish);
    steps
}

/// Open the setup at its first step.
pub fn start(state: &mut State) {
    state.setup_step = 0;
    state.status.clear();
    state.screen = Screen::Setup;
}

fn leave(state: &mut State) {
    state.status.clear();
    state.screen = Screen::Home;
}

fn title(step: Step) -> (&'static str, &'static str) {
    match step {
        Step::Welcome => (
            "Welcome to onerarrt",
            "A few questions and your library is ready. Everything here can be changed later in Settings.",
        ),
        Step::Libraries => (
            "Where is your media?",
            "Folders on this server, one per kind of media. Leave a kind empty if you do not keep it.",
        ),
        Step::Metadata => (
            "Posters and titles",
            "TMDB gives each file its poster and title, and lets you request what you do not have.",
        ),
        Step::Languages => (
            "Audio and subtitles",
            "Picked automatically when a video starts, when the file has them.",
        ),
        Step::Downloads => (
            "Download client",
            "Where releases are sent. Skip this if you only play what is already on disk.",
        ),
        Step::Indexers => (
            "Indexers",
            "The trackers searched for releases. You can add more later.",
        ),
        Step::Finish => (
            "All set",
            "The first scan reads your folders and finds posters. It can take a few minutes on a large library.",
        ),
    }
}

fn body(state: &State, kit: &Kit, step: Step) -> El {
    match step {
        Step::Welcome => general::language(state, kit),
        Step::Libraries => libraries::folders(state, kit),
        Step::Metadata => general::metadata(state, kit),
        Step::Languages => playback::languages(state, kit),
        Step::Downloads => super::body(state, kit, Section::Downloads),
        Step::Indexers => super::body(state, kit, Section::Indexers),
        Step::Finish => col(),
    }
}

/// Move on, saving what the step needs saved first.
fn next(state: &mut State) {
    let steps = steps(state);
    let step = steps[state.setup_step.min(steps.len() - 1)];
    match step {
        Step::Libraries => libraries::save(state),
        Step::Finish => {
            libraries::scan(state);
            leave(state);
            return;
        }
        _ => {}
    }
    state.status.clear();
    state.setup_step = (state.setup_step + 1).min(steps.len() - 1);
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let steps = steps(state);
    let index = state.setup_step.min(steps.len() - 1);
    let step = steps[index];
    let (heading, intro) = title(step);
    let t = |key| i18n::t(state.lang, key);

    let mut footer = row().w_full().gap(8.0).items_center();
    if index > 0 {
        footer = footer.child(
            Button::new(t("Back"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| s.setup_step = s.setup_step.saturating_sub(1))
                .build(kit),
        );
    }
    footer = footer
        .child(row().grow(1.0))
        .child(
            Button::new(t("Skip setup"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(leave)
                .build(kit),
        )
        .child(
            Button::new(t(if step == Step::Finish {
                "Scan and start"
            } else {
                "Next"
            }))
            .variant(ButtonVariant::Submit)
            .on_press(next)
            .build(kit),
        );

    let mut card = col()
        .w_full()
        .max_w(680.0)
        .gap(24.0)
        .padding(32.0)
        .radius(kit.radius.lg)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(
            text(format!("Step {} of {}", index + 1, steps.len()))
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        )
        .child(
            col()
                .gap(8.0)
                .child(
                    text(t(heading))
                        .font(TextStyle::new(26.0, 600.0).lh(34.0))
                        .color(kit.c.text_base),
                )
                .child(
                    text(t(intro))
                        .font(kit.ty.body)
                        .color(kit.c.text_muted)
                        .wrap(),
                ),
        )
        .child(body(state, kit, step));
    if !state.status.trim().is_empty() {
        card = card.child(
            text(state.status.clone())
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .wrap(),
        );
    }
    col()
        .w_full()
        .items_center()
        .py(48.0)
        .child(card.child(footer))
}
