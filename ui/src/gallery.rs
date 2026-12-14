//! Component gallery: every shared onerarrt UI piece, live, in one window.
//!
//! Native: `cargo run --example gallery -p onerarrt-ui`.
//! Web: `scripts/web-build.sh onerarrt-ui --example gallery --out target/gallery-web`.
//!
//! Keep this in sync by hand: AGENTS.md requires any new shared component, or any visual
//! change to an existing one, to be reflected here too.

use crate::theme::{self, tokens};
use crate::{components, icons};
use rune::{Cx, El, ScrollSpec, SurfaceFit, TextEdit, col, el, icon, row, text};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, Card, ControlSize, Divider, Field, IconButton,
    IconButtonVariant, Kit, Menu, MenuEntry, MenuItem, Placement, Progress, SegmentedControl,
    Select, SelectAppearance, Sidebar, SidebarRow, SidebarSection, Slider, TextInput, Toolbar,
    root,
};

/// Live gallery state: the inputs the stories edit.
pub struct State {
    name: TextEdit,
    view_mode: usize,
    menu_open: bool,
    submenu_open: bool,
    shell_nav_open: bool,
    /// The public-domain film behind the watch story. Browsers only: native builds here have
    /// no video backend, and the golden tests need a still frame.
    film: Option<rune::Player>,
    pub theme: &'static str,
    pub dark: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            name: TextEdit::new(""),
            view_mode: 0,
            menu_open: false,
            submenu_open: false,
            shell_nav_open: true,
            film: None,
            theme: theme::GLASS_THEME,
            dark: true,
        }
    }
}

/// Gallery state pinned to one theme and appearance, for the golden tests.
pub fn state(theme: &'static str, dark: bool) -> State {
    State {
        theme,
        dark,
        ..State::default()
    }
}

/// The film the watch story plays: a public-domain film `scripts/gallery-web.sh` copies beside
/// the page. Browsers only, and only on press: the runtime must be up before a player exists,
/// and a 78-minute film must not start by itself.
#[cfg(target_arch = "wasm32")]
fn start_film(state: &mut State) {
    if state.film.is_some() {
        return;
    }
    let player = rune::Player::url("media/demo-film.mp4".to_string());
    // Browsers only autoplay muted media, and the story has no controls to unmute.
    player.set_muted(true);
    player.play();
    crate::hls::expose_player(&player);
    state.film = Some(player);
}

#[cfg(not(target_arch = "wasm32"))]
fn start_film(_: &mut State) {}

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

/// Watch over a real film: the glass chrome the player puts on the picture. The film is in the
/// public domain (CC0 on archive.org); it plays when `scripts/gallery-web.sh` copied it beside
/// the page, and the same story falls back to a still gradient. Lines behind the chrome prove
/// that the blur is live. The stage keeps the demo film's 4:3 ratio, so the picture fills it
/// whole at any width instead of being cropped to a fixed height.
fn frosted_story(film: Option<&rune::Player>, kit: &Kit) -> El {
    let detail = col()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .padding(20.0)
        .justify_between()
        .child(
            col()
                .gap(6.0)
                .child(
                    text("Nosferatu".to_string())
                        .font(kit.ty.body)
                        .color(kit.c.text_contrast),
                )
                .child(
                    text("1922 · Horror · 1 h 34".to_string())
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                ),
        )
        .child(
            text("The picture keeps moving behind the glass.".to_string())
                .font(kit.ty.small)
                .color(kit.c.text_contrast),
        );

    let bar = row()
        .pin(Some(16.0), None, Some(16.0), Some(16.0))
        .gap(12.0)
        .padding(10.0)
        .radius(kit.radius.md)
        .fill(theme::tint(kit, rune::Color::BLACK.alpha(0.6)))
        .backdrop_blur(theme::blur(kit))
        .child(
            IconButton::new(&icons::PLAY)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .label("Play the film")
                .on_press(|state: &mut State| start_film(state))
                .build(kit),
        )
        .child(
            text("0:00 / 1:34:00".to_string())
                .font(kit.ty.small)
                .color(kit.c.text_contrast),
        )
        .child(Progress::new(Some(0.0)).show_value().build(kit));

    let mut stage = el()
        .w_full()
        .aspect_ratio(4.0 / 3.0)
        .radius(kit.radius.lg)
        .clip_rounded(kit.radius.lg)
        .linear_gradient(
            120.0,
            [
                (0.0, kit.c.bg_accent),
                (0.5, kit.c.layer_03),
                (1.0, kit.c.bg_contrast),
            ],
        );
    // Hand the surface to the renderer only once the browser has a decoded frame: importing a
    // video element any earlier panics inside wgpu on WebGPU.
    if let Some(player) = film.filter(|player| player.state() == rune::PlayerState::Playing) {
        stage = stage.video(player, SurfaceFit::Fill);
    }
    stage.child(detail).child(bar)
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

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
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
        .child(story(
            &kit,
            "Watch over a real film",
            frosted_story(state.film.as_ref(), &kit),
        ))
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
                crate::i18n::Lang::En,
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
                crate::i18n::Lang::En,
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
            components::shelf::<State>(
                &kit,
                "Continue watching",
                0.0,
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
                "See all",
                0.0,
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
            "Wide cards in a full-bleed shelf, the first one open",
            components::shelf::<State>(
                &kit,
                "Recently added",
                tokens::PAGE_GUTTER,
                vec![
                    components::media_card_wide(
                        &kit,
                        "Test Movie",
                        "Film · 2024 · 1080p",
                        None,
                        Some(components::Preview {
                            facts: "2024 · 1 h 36 · Action",
                            overview: "Open, as when the pointer rests on it: the facts and \
                                       the synopsis slide out beside the picture.",
                            clip: None,
                            play: "Play",
                        }),
                        |_: &mut State| {},
                        |_: &mut State| {},
                        |_: &mut State, _, _: &mut rune::Tx| {},
                    ),
                    components::media_card_wide(
                        &kit,
                        "Test Show",
                        "S1 E4 · Resume at 12:04",
                        None,
                        None,
                        |_: &mut State| {},
                        |_: &mut State| {},
                        |_: &mut State, _, _: &mut rune::Tx| {},
                    ),
                ],
            ),
        ))
        .child(story(
            &kit,
            "Hero banner",
            components::hero_banner(
                &kit,
                components::Hero {
                    badge: "New",
                    title: "Test Movie",
                    logo: None,
                    facts: "2024 · 1 h 36",
                    genres: &["Action".to_string(), "Thriller".to_string()],
                    overview: "A short synopsis, as TMDB writes it: two or three lines that say \
                               what the film is about without giving the ending away.",
                    // A still from the film, which `scripts/gallery-web.sh` writes beside the page.
                    backdrop: crate::catalog::backdrop::pixels("media/hero.jpg").as_ref(),
                    clip: None,
                    at: 1,
                    count: 5,
                    play: "Play",
                    info: "ⓘ  More info",
                },
                0.0,
                |_: &mut State| {},
                |_: &mut State| {},
                |_: &mut State, _| {},
            ),
        ))
        .child(story(
            &kit,
            "Hero banner on a title's page (one title, a watched toggle beside Play)",
            components::hero_banner(
                &kit,
                components::Hero {
                    badge: "",
                    title: "Test Movie",
                    logo: None,
                    facts: "A tagline, when TMDB has one.",
                    genres: &["Drama".to_string()],
                    overview: "The synopsis, under the title, over the backdrop.",
                    backdrop: crate::catalog::backdrop::pixels("media/hero.jpg").as_ref(),
                    clip: None,
                    at: 0,
                    count: 1,
                    play: "Resume at 12:04",
                    info: "✓  Mark watched",
                },
                0.0,
                |_: &mut State| {},
                |_: &mut State| {},
                |_: &mut State, _| {},
            ),
        ))
        .child(story(
            &kit,
            "Episode cards on a series page (started, then one with no file yet)",
            row()
                .gap(24.0)
                .child(components::episode_card(
                    &kit,
                    components::EpisodeCard {
                        number: 3,
                        title: "The Long Night",
                        meta: "12 Mar 2024 · 52 min · Resume at 18:40",
                        overview: "What the episode is about, in two lines at most, as TMDB \
                                   writes it for the season.",
                        still: None,
                        progress: Some(0.36),
                        playable: true,
                    },
                    |_: &mut State| {},
                    row().child(
                        Button::new("Details")
                            .variant(ButtonVariant::GhostMuted)
                            .build(&kit),
                    ),
                ))
                .child(components::episode_card(
                    &kit,
                    components::EpisodeCard {
                        number: 4,
                        title: "Homecoming",
                        meta: "19 Mar 2024 · 49 min · No file yet",
                        overview: "",
                        still: None,
                        progress: None,
                        playable: false,
                    },
                    |_: &mut State| {},
                    row().child(
                        Button::new("Request")
                            .variant(ButtonVariant::GhostMuted)
                            .build(&kit),
                    ),
                )),
        ))
        .child(story(
            &kit,
            "Ambient wash behind Home (the hero's picture, shrunk, faded into the page and stretched)",
            col()
                .w_full()
                .h(180.0)
                .clip_rounded(12.0)
                .child(components::ambient(
                    &kit,
                    crate::catalog::backdrop::pixels("media/hero.jpg").as_ref(),
                    "media/hero.jpg",
                )),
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

/// The gallery application, ready to run natively or in the browser.
pub fn app() -> rune::App<State> {
    rune::App::new(rune::AppSpec {
        setup: Some(|_, waker| crate::catalog::backdrop::setup(waker)),
        ..rune::AppSpec::new("onerarrt gallery", (1200.0, 900.0), State::default, view)
    })
}
