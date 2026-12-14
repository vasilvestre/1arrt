//! Settings, one area at a time: a list of areas on the left and the chosen one on the
//! right, the way media servers and the *arr apps lay them out. The first-run setup
//! walks through the same forms.

mod access;
mod downloads;
mod general;
pub mod guests;
mod indexers;
pub mod libraries;
mod logs;
mod notifications;
pub mod playback;
mod profiles;
mod request_rules;
mod sessions;
pub mod setup;
mod transcoding;
mod users;

use crate::{Caps, State, i18n};
use rune::{Cx, El, TextStyle, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

pub use transcoding::{TranscodeInfo, apply as apply_transcode};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    General,
    Playback,
    Languages,
    Transcoding,
    Libraries,
    Downloads,
    Indexers,
    Notifications,
    Access,
    Operations,
    Users,
    GuestLinks,
    RequestRules,
    Profiles,
    Torrents,
    Automation,
    Sessions,
}

/// Every area in list order: URL name, title and what it covers.
const SECTIONS: [(Section, &str, &str, &str); 17] = [
    (
        Section::General,
        "general",
        "General",
        "Interface language, metadata and what this server runs on.",
    ),
    (
        Section::Playback,
        "playback",
        "Playback",
        "How videos start, which quality they play at and how the player behaves.",
    ),
    (
        Section::Languages,
        "languages",
        "Audio & subtitles",
        "The audio and subtitle languages picked when a video starts.",
    ),
    (
        Section::Transcoding,
        "transcoding",
        "Transcoding",
        "How videos are converted when a browser cannot play the file as it is.",
    ),
    (
        Section::Libraries,
        "libraries",
        "Libraries",
        "The folders scanned for each kind of media.",
    ),
    (
        Section::Downloads,
        "downloads",
        "Downloads",
        "Where grabs are sent and where finished downloads are imported from.",
    ),
    (
        Section::Indexers,
        "indexers",
        "Indexers",
        "The trackers searched for releases. Torznab, Newznab and Prowlarr all work.",
    ),
    (
        Section::Notifications,
        "notifications",
        "Notifications",
        "Webhooks called when something is grabbed, imported or fails.",
    ),
    (
        Section::Access,
        "access",
        "Remote access",
        "Which addresses to listen on and who may connect.",
    ),
    (
        Section::Operations,
        "operations",
        "Operations",
        "Recent server log lines. Secrets are redacted before they reach this screen.",
    ),
    (
        Section::Users,
        "users",
        "Users",
        "Accounts allowed to sign in, their roles and what each one may do.",
    ),
    (
        Section::GuestLinks,
        "guest-links",
        "Guest links",
        "Temporary view-only invitations with an expiry and an open limit.",
    ),
    (
        Section::RequestRules,
        "request-rules",
        "Request rules",
        "Whether requested titles are approved automatically or wait for an admin.",
    ),
    (
        Section::Profiles,
        "quality-profiles",
        "Quality profiles",
        "Resolution and language rules a grab must pass.",
    ),
    (
        Section::Torrents,
        "torrents",
        "Torrents",
        "The download client's health, torrents, trackers, RSS feeds and rules.",
    ),
    (
        Section::Automation,
        "automation",
        "Automation",
        "Rules that pause, delete or tag torrents once they meet a condition.",
    ),
    (
        Section::Sessions,
        "sessions",
        "Sessions",
        "People playing right now, with the option to stop a stream.",
    ),
];

impl Section {
    fn entry(self) -> &'static (Section, &'static str, &'static str, &'static str) {
        SECTIONS
            .iter()
            .find(|(section, ..)| *section == self)
            .unwrap_or(&SECTIONS[0])
    }

    /// The area's name in `?section=`.
    pub fn slug(self) -> &'static str {
        self.entry().1
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        SECTIONS
            .iter()
            .find(|(_, name, ..)| *name == slug)
            .map(|(section, ..)| *section)
    }

    pub fn title(self) -> &'static str {
        self.entry().2
    }

    pub fn description(self) -> &'static str {
        self.entry().3
    }

    /// Whether this build serves the area's routes.
    pub fn available(self, caps: &Caps) -> bool {
        match self {
            Section::Transcoding => caps.media,
            Section::Downloads | Section::Indexers => caps.arr,
            Section::RequestRules | Section::Torrents | Section::Automation => caps.arr,
            Section::Profiles => caps.arr,
            Section::Sessions => caps.platform,
            _ => true,
        }
    }
}

/// Open an area, fetching what it shows.
pub fn open(state: &mut State, section: Section) {
    state.settings_section = section;
    state.status.clear();
    match section {
        Section::Transcoding => transcoding::load(),
        Section::Operations => logs::load(&state.logs_level),
        Section::Users => users::load(state),
        Section::GuestLinks => guests::load(),
        Section::RequestRules => request_rules::load(state),
        Section::Profiles => profiles::load(state),
        Section::Torrents => downloads::torrents::load(state),
        Section::Automation => downloads::automation::load(state),
        Section::Sessions => sessions::load(state),
        Section::Notifications => notifications::load(state),
        _ => {}
    }
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let section = if state.settings_section.available(&state.caps) {
        state.settings_section
    } else {
        Section::General
    };
    let mut content = col().grow(1.0).min_w(0.0).max_w(720.0).gap(20.0).child(
        col()
            .gap(4.0)
            .child(
                text(i18n::t(state.lang, section.title()))
                    .font(TextStyle::new(22.0, 600.0).lh(28.0))
                    .color(kit.c.text_base),
            )
            .child(
                text(section.description())
                    .font(kit.ty.body)
                    .color(kit.c.text_muted)
                    .wrap(),
            ),
    );
    if !state.status.trim().is_empty() {
        content = content.child(
            text(state.status.clone())
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .wrap(),
        );
    }
    content = content.child(body(state, kit, section));
    row()
        .w_full()
        .gap(32.0)
        .items_start()
        .child(nav(state, kit, section))
        .child(content)
}

/// The form of one area, as both Settings and the setup show it.
pub fn body(state: &State, kit: &Kit, section: Section) -> El {
    match section {
        Section::General => general::view(state, kit),
        Section::Playback => playback::controls(state, kit),
        Section::Languages => playback::languages(state, kit),
        Section::Transcoding => transcoding::view(state, kit),
        Section::Libraries => libraries::view(state, kit),
        Section::Downloads => downloads::view(state, kit),
        Section::Indexers => indexers::view(state, kit),
        Section::Notifications => notifications::view(state, kit),
        Section::Access => access::view(state, kit),
        Section::Operations => logs::view(state, kit),
        Section::Users => users::view(state, kit),
        Section::GuestLinks => guests::view(state, kit),
        Section::RequestRules => request_rules::view(state, kit),
        Section::Profiles => profiles::view(state, kit),
        Section::Torrents => downloads::torrents::view(state, kit),
        Section::Automation => downloads::automation::view(state, kit),
        Section::Sessions => sessions::view(state, kit),
    }
}

fn nav(state: &State, kit: &Kit, current: Section) -> El {
    let mut list = col().w(200.0).gap(2.0).role("navigation").label("Settings");
    for (section, ..) in SECTIONS {
        if !section.available(&state.caps) {
            continue;
        }
        list = list.child(
            Button::new(i18n::t(state.lang, section.title()))
                .variant(if section == current {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::GhostMuted
                })
                .on_press(move |s: &mut State| open(s, section))
                .build(kit),
        );
    }
    list.child(
        col().pt(16.0).child(
            Button::new(i18n::t(state.lang, "Run the setup again"))
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| setup::start(s))
                .build(kit),
        ),
    )
}

/// A titled group of settings inside an area.
pub fn group(kit: &Kit, title: &str, description: &str) -> El {
    let mut header = col().w_full().gap(4.0).child(
        text(title.to_string())
            .font(kit.ty.body_medium)
            .color(kit.c.text_base),
    );
    if !description.is_empty() {
        header = header.child(
            text(description.to_string())
                .font(kit.ty.caption())
                .color(kit.c.text_muted)
                .wrap(),
        );
    }
    col()
        .w_full()
        .gap(16.0)
        .padding(20.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_02)
        .border(1.0, kit.c.border_base)
        .child(header)
}

/// A form control with its label shown above it.
pub fn labelled(kit: &Kit, label: &str, control: El) -> El {
    rune_kit::Field::new()
        .label(label)
        .control(control)
        .build(kit)
}

pub type ChipAction = Box<dyn Fn(&mut State)>;

/// A labelled row of choices; the chosen one is filled. Pressing one applies it at once.
pub fn chips(
    kit: &Kit,
    label: &str,
    items: impl IntoIterator<Item = (String, bool, ChipAction)>,
) -> El {
    let mut choices = row().w_full().flex_wrap().gap(8.0).items_center();
    for (title, active, action) in items {
        choices = choices.child(
            Button::new(title)
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |state: &mut State| action(state))
                .build(kit),
        );
    }
    col()
        .w_full()
        .gap(8.0)
        .child(
            text(label.to_string())
                .font(kit.ty.small_medium)
                .color(kit.c.text_base),
        )
        .child(choices)
}
