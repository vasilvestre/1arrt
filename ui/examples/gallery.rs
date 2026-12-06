#![forbid(unsafe_code)]
//! Component gallery: every shared onerarrt UI piece, live, in one window.
//!
//! `cargo run --example gallery -p onerarrt-ui`
//!
//! Keep this in sync by hand: AGENTS.md requires any new shared component, or any visual
//! change to an existing one, to be reflected here too.

use onerarrt_ui::components;
use onerarrt_ui::theme::{self, tokens};
use rune::{Cx, El, ScrollSpec, TextEdit, col, row};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, Card, Divider, Field, Kit, Progress,
    SegmentedControl, Select, SelectAppearance, Slider, TextInput, root,
};

struct State {
    name: TextEdit,
    view_mode: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            name: TextEdit::new(""),
            view_mode: 0,
        }
    }
}

/// One labeled story: a heading plus a live instance of the component.
fn story(kit: &Kit, title: &str, body: El) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(components::section_title(kit, title))
        .child(body)
}

fn button_row(kit: &Kit) -> El {
    let variants = [
        ("Submit", ButtonVariant::Submit),
        ("Outline", ButtonVariant::Outline),
        ("Contrast", ButtonVariant::Contrast),
        ("Ghost", ButtonVariant::Ghost),
        ("GhostMuted", ButtonVariant::GhostMuted),
        ("GhostFaint", ButtonVariant::GhostFaint),
        ("Danger", ButtonVariant::Danger),
        ("Warning", ButtonVariant::Warning),
        ("Loading", ButtonVariant::Loading),
    ];
    let mut group = row().gap(8.0);
    for (label, variant) in variants {
        group = group.child(
            Button::new(label)
                .variant(variant)
                .on_press(|_: &mut State| {})
                .build(kit),
        );
    }
    group
}

fn badge_row(kit: &Kit) -> El {
    row()
        .gap(8.0)
        .child(Badge::new("Neutral").build(kit))
        .child(
            Badge::new("Accent")
                .variant(BadgeVariant::Accent)
                .build(kit),
        )
        .child(
            Badge::new("Subtle")
                .variant(BadgeVariant::Subtle)
                .build(kit),
        )
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    let _ = cx;
    let kit: Kit = theme::kit(true);
    let mut layer: Vec<El> = Vec::new();

    let fields = col().gap(16.0).max_w(420.0).child(
        Field::new()
            .label("Name")
            .prefix("Shown above the input.")
            .control(
                TextInput::new(&state.name)
                    .on_edit(|s: &mut State| &mut s.name)
                    .label("Name")
                    .placeholder("Jane Doe")
                    .width(None)
                    .build(&kit),
            )
            .build(&kit),
    );

    let progress = Progress::new(Some(0.42))
        .label("42%")
        .show_value()
        .build(&kit);

    let segmented = SegmentedControl::new(&["List", "Grid"], Some(state.view_mode))
        .on_pick::<State>(|s, i, _tx| s.view_mode = i)
        .build(&kit);

    let slider = Slider::new("demo-slider", 0.5)
        .range(0.0..=1.0)
        .width(240.0)
        .label("Volume")
        .hide_label()
        .build(&kit);

    let select = Select::new("demo-select", &["One", "Two", "Three"])
        .appearance(SelectAppearance::Field)
        .width(200.0)
        .label("Pick one")
        .placeholder("Choose")
        .current(None)
        .open(false)
        .on_toggle(|_: &mut State| {})
        .on_close(|_: &mut State| {})
        .on_choose(|_: &mut State, _v: &str, _tx| {})
        .build(&kit, &mut layer);

    let cards = row()
        .gap(16.0)
        .child(
            Card::new()
                .title("Active", None)
                .description("12 downloads")
                .build(&kit),
        )
        .child(
            Card::new()
                .description("No downloads queued. Search and grab a release to start one.")
                .build(&kit),
        );

    let stats = row()
        .gap(24.0)
        .child(components::stat(&kit, "Movies", "482"))
        .child(components::stat(&kit, "Series", "61"));

    let empty = components::empty_state(
        &kit,
        "Nothing here",
        "This is what an empty list looks like.",
    );

    let banner = components::reload_banner(&kit, |_: &mut State| {});

    let content = col()
        .w_full()
        .max_w(tokens::CONTENT_MAX_W)
        .gap(28.0)
        .child(components::page_header(
            &kit,
            "Component gallery",
            "Every shared onerarrt UI piece, live.",
        ))
        .child(story(&kit, "Buttons", button_row(&kit)))
        .child(story(&kit, "Badges", badge_row(&kit)))
        .child(story(&kit, "Fields", fields))
        .child(story(&kit, "Progress", progress))
        .child(story(&kit, "Segmented control", segmented))
        .child(story(&kit, "Slider", slider))
        .child(story(&kit, "Select", select))
        .child(story(&kit, "Cards", cards))
        .child(story(&kit, "Stat", stats))
        .child(story(&kit, "Empty state", empty))
        .child(story(&kit, "Reload banner", banner))
        .child(story(&kit, "Divider", Divider::horizontal().build(&kit)));

    let page = col()
        .w_full()
        .h_full()
        .grow(1.0)
        .padding(tokens::SPACE_4)
        .fill(kit.c.bg_base)
        .scroll(ScrollSpec::default())
        .child(content);

    root(page, layer)
}

fn main() {
    rune::App::new(rune::AppSpec::new(
        "onerarrt gallery",
        (1200.0, 900.0),
        State::default,
        view,
    ))
    .run();
}
