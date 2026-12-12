#![forbid(unsafe_code)]
//! Component gallery: every shared onerarrt UI piece, live, in one window.
//!
//! `cargo run --example gallery -p onerarrt-ui`
//!
//! Keep this in sync by hand: AGENTS.md requires any new shared component, or any visual
//! change to an existing one, to be reflected here too.

use onerarrt_ui::theme::{self, tokens};
use onerarrt_ui::{components, icons};
use rune::{Cx, El, ScrollSpec, TextEdit, col, icon, row, text};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, Card, ControlSize, Divider, Field, IconButton,
    IconButtonVariant, Kit, Menu, MenuEntry, MenuItem, Placement, Progress, SegmentedControl,
    Select, SelectAppearance, Sidebar, SidebarRow, SidebarSection, Slider, TextInput, Toolbar,
    root,
};

struct State {
    name: TextEdit,
    view_mode: usize,
    menu_open: bool,
    submenu_open: bool,
    shell_nav_open: bool,
    theme: &'static str,
    dark: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            name: TextEdit::new(""),
            view_mode: 0,
            menu_open: false,
            submenu_open: false,
            shell_nav_open: true,
            theme: theme::DEFAULT_THEME,
            dark: true,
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

/// The player's icon buttons, as they sit on the picture.
fn player_icons(kit: &Kit) -> El {
    let mut group = row()
        .gap(8.0)
        .padding(8.0)
        .fill(rune::Color::BLACK.alpha(0.6));
    for (icon, label) in [
        (&icons::PLAY, "Play"),
        (&icons::PAUSE, "Pause"),
        (&icons::PREVIOUS, "Previous episode"),
        (&icons::NEXT, "Next episode"),
        (&icons::BACK, "Close player"),
        (&icons::VOLUME, "Mute"),
        (&icons::MUTED, "Unmute"),
        (&icons::GEAR, "Options"),
        (&icons::PIP, "Picture-in-Picture"),
        (&icons::FULLSCREEN, "Fullscreen"),
        (&icons::EXIT_FULLSCREEN, "Exit fullscreen"),
    ] {
        group = group.child(
            IconButton::new(icon)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Large)
                .label(label)
                .on_press(|_: &mut State| {})
                .build(kit),
        );
    }
    group
}

/// The app shell furniture: sidebar with collapsible groups, toolbar with search and the
/// account chip. Every screen sits inside it, so its look belongs here too.
fn shell_story(state: &State, kit: &Kit) -> El {
    let rows = [
        ("Discover", &icons::COMPASS),
        ("Requests", &icons::INBOX),
        ("Downloads", &icons::DOWNLOAD),
    ]
    .into_iter()
    .map(|(label, glyph)| {
        SidebarRow::new(label)
            .icon(glyph)
            .selected(label == "Discover")
            .build(kit)
    })
    .collect::<Vec<_>>();
    let sidebar = Sidebar::new()
        .label("Navigation")
        .inset(10.0)
        .row_gap(2.0)
        .header(
            row()
                .items_center()
                .gap(8.0)
                .child(icon(&icons::PLAY, 16.0).color(kit.c.bg_accent))
                .child(
                    text("onerarrt".to_string())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base),
                ),
        )
        .section(
            SidebarSection::new("Get media")
                .collapsed(!state.shell_nav_open)
                .on_toggle(|s: &mut State, _| s.shell_nav_open = !s.shell_nav_open)
                .rows(rows),
        )
        .footer(SidebarRow::new("Watch").icon(&icons::PLAY).build(kit))
        .build(kit);
    let toolbar = Toolbar::new()
        .center(
            TextInput::new(&state.name)
                .on_edit(|s: &mut State| &mut s.name)
                .placeholder("Search releases")
                .leading_icon(&icons::SEARCH)
                .plain()
                .width(Some(320.0))
                .build(kit),
        )
        .trailing(
            IconButton::new(&icons::USER)
                .variant(IconButtonVariant::Ghost)
                .label("Account")
                .build(kit),
        )
        .build(kit);
    row()
        .w_full()
        .h(240.0)
        .radius(kit.radius.lg)
        .border(1.0, kit.c.border_muted)
        .child(col().w(200.0).h_full().fill(kit.c.layer_01).child(sidebar))
        .child(
            col()
                .w_full()
                .h_full()
                .grow(1.0)
                .fill(kit.c.bg_base)
                .child(toolbar)
                .child(
                    col().w_full().grow(1.0).padding(16.0).child(
                        text("Screen content".to_string())
                            .font(kit.ty.small)
                            .color(kit.c.text_muted),
                    ),
                ),
        )
}

/// An icon button opening a menu of checked choices in a submenu, as the player's gear does.
fn gear_menu(state: &State, kit: &Kit, layer: &mut Vec<El>) -> El {
    let choices = ["auto", "1080p", "720p"]
        .into_iter()
        .map(|choice| MenuEntry::item(MenuItem::new(choice).checked(choice == "auto")))
        .collect();
    Menu::new("demo-gear")
        .trigger(
            IconButton::new(&icons::GEAR)
                .label("Options")
                .expanded(state.menu_open)
                .on_press(|s: &mut State| s.menu_open = !s.menu_open)
                .build(kit),
        )
        .placement(Placement::BottomStart)
        .item(
            MenuItem::new("Quality")
                .badge("auto")
                .submenu(choices, state.submenu_open)
                .on_submenu(|s: &mut State, open| s.submenu_open = open),
        )
        .open(state.menu_open)
        .on_close(|s: &mut State| s.menu_open = false)
        .build(kit, layer)
}

/// The themes row: one button per preset, filled when it is the one live on this page.
fn theme_row(state: &State, kit: &Kit) -> El {
    let mut group = row().gap(8.0);
    for name in theme::THEMES {
        group = group.child(
            Button::new(name)
                .variant(if state.theme == name {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut State| s.theme = name)
                .build(kit),
        );
    }
    group
}

/// The appearance row: dark or light, for the live theme.
fn appearance_row(state: &State, kit: &Kit) -> El {
    let mut group = row().gap(8.0);
    for (label, dark) in [("Dark", true), ("Light", false)] {
        group = group.child(
            Button::new(label)
                .variant(if state.dark == dark {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut State| s.dark = dark)
                .build(kit),
        );
    }
    group
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    let _ = cx;
    let kit: Kit = theme::kit(state.theme, state.dark);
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

    let labels = row()
        .gap(8.0)
        .child(components::chip(&kit, "Drama"))
        .child(components::chip(&kit, "Science Fiction"))
        .child(components::chip(&kit, "Returning Series"));

    let people = row()
        .gap(16.0)
        .child(components::person_card(
            &kit,
            "Ana Ruiz",
            "Captain Vega",
            None,
        ))
        .child(components::person_card(&kit, "Tom Bell", "Director", None));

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
        .child(story(&kit, "Themes", theme_row(state, &kit)))
        .child(story(&kit, "Appearance", appearance_row(state, &kit)))
        .child(story(&kit, "Buttons", button_row(&kit)))
        .child(story(&kit, "Badges", badge_row(&kit)))
        .child(story(&kit, "Player icons", player_icons(&kit)))
        .child(story(&kit, "Gear menu", gear_menu(state, &kit, &mut layer)))
        .child(story(&kit, "Shell", shell_story(state, &kit)))
        .child(story(&kit, "Fields", fields))
        .child(story(&kit, "Progress", progress))
        .child(story(&kit, "Segmented control", segmented))
        .child(story(&kit, "Slider", slider))
        .child(story(&kit, "Select", select))
        .child(story(&kit, "Cards", cards))
        .child(story(&kit, "Stat", stats))
        .child(story(
            &kit,
            "Status banner",
            components::status_banner(
                &kit,
                onerarrt_ui::i18n::Lang::En,
                "3 results · imported Test Movie",
                |_: &mut State| {},
            ),
        ))
        .child(story(
            &kit,
            "Loading placeholders",
            components::skeleton_lines(&kit, 3),
        ))
        .child(story(
            &kit,
            "Attention banner",
            components::attention_banner(
                &kit,
                onerarrt_ui::i18n::Lang::En,
                "2 grabs failed",
                "Open downloads",
                |_: &mut State| {},
            ),
        ))
        .child(story(&kit, "Genres and tags", labels))
        .child(story(&kit, "People", people))
        .child(story(
            &kit,
            "Media cards in a shelf",
            components::shelf(
                &kit,
                "Continue watching",
                vec![
                    components::media_card(
                        &kit,
                        "Test Movie",
                        "Resume at 12:04",
                        false,
                        None,
                        |_: &mut State| {},
                    ),
                    components::media_card(
                        &kit,
                        "Test Show",
                        "3 / 8 watched",
                        false,
                        None,
                        |_: &mut State| {},
                    ),
                    components::media_card(
                        &kit,
                        "Selected",
                        "Bulk selection",
                        true,
                        None,
                        |_: &mut State| {},
                    ),
                ],
            ),
        ))
        .child(story(
            &kit,
            "Linked shelf",
            components::shelf_linked(
                &kit,
                "Movies",
                vec![components::media_card(
                    &kit,
                    "Test Movie",
                    "2024",
                    false,
                    None,
                    |_: &mut State| {},
                )],
                |_: &mut State| {},
            ),
        ))
        .child(story(
            &kit,
            "Hero banner",
            components::hero_banner(
                &kit,
                "Test Movie",
                "2024 · Action",
                None,
                |_: &mut State| {},
            ),
        ))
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
