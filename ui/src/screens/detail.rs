use crate::{LibraryItem, Screen, State, components};
use rune::{Cx, El, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Select, SelectAppearance, root};

const AUDIO: [&str; 3] = ["English 5.1", "English Stereo", "Japanese 5.1"];
const SUBTITLES: [&str; 4] = ["Off", "English", "Spanish", "French"];

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

    let Some(item) = state.library.first() else {
        return components::empty_state(
            kit,
            "No item selected",
            "Scan a library folder to populate your library.",
        );
    };

    let mut layer = Vec::new();

    let audio = Select::new("track", &AUDIO)
        .appearance(SelectAppearance::Field)
        .width(220.0)
        .label("Audio track")
        .placeholder("Choose track")
        .current(Some("English 5.1"))
        .open(false)
        .on_toggle(|_: &mut State| {})
        .on_close(|_: &mut State| {})
        .on_choose(|_: &mut State, _v: &str, _tx| {})
        .build(kit, &mut layer);

    let subtitles = Select::new("subtitle", &SUBTITLES)
        .appearance(SelectAppearance::Field)
        .width(220.0)
        .label("Subtitle")
        .placeholder("Choose subtitle")
        .current(Some("Off"))
        .open(false)
        .on_toggle(|_: &mut State| {})
        .on_close(|_: &mut State| {})
        .on_choose(|_: &mut State, _v: &str, _tx| {})
        .build(kit, &mut layer);

    let play = Button::new("Play")
        .variant(ButtonVariant::Contrast)
        .on_press(|s: &mut State| s.screen = Screen::Player)
        .build(kit);
    let watchlist = Button::new("Add to watchlist")
        .on_press(|_: &mut State| {})
        .build(kit);

    let hero = surface(kit).child(
        row().w_full().gap(24.0).child(poster(kit, item)).child(
            col()
                .grow(1.0)
                .gap(16.0)
                .child(
                    text(item.title.clone())
                        .font(TextStyle::new(24.0, 600.0).lh(32.0))
                        .color(kit.c.text_base),
                )
                .child(
                    row()
                        .w_full()
                        .gap(32.0)
                        .child(components::stat(kit, "Kind", item.kind.clone()))
                        .child(components::stat(kit, "Year", item.year_label()))
                        .child(components::stat(kit, "Size", item.size_label())),
                )
                .child(row().gap(8.0).child(play).child(watchlist))
                .child(
                    row()
                        .gap(16.0)
                        .child(select_field(kit, "Audio", audio))
                        .child(select_field(kit, "Subtitles", subtitles)),
                ),
        ),
    );

    root(hero, layer)
}

fn poster(kit: &Kit, item: &LibraryItem) -> El {
    let initial = item
        .title
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    el().w(180.0)
        .h(260.0)
        .radius(8.0)
        .fill(kit.c.layer_02)
        .border(1.0, kit.c.border_muted)
        .items_center()
        .justify_center()
        .child(
            text(initial)
                .font(TextStyle::new(48.0, 700.0))
                .color(kit.c.text_faint),
        )
}

fn surface(kit: &Kit) -> El {
    col()
        .w_full()
        .padding(24.0)
        .gap(24.0)
        .radius(kit.radius.lg)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
}

fn select_field(kit: &Kit, label: &str, select: El) -> El {
    col()
        .gap(8.0)
        .child(
            text(label.to_string())
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        )
        .child(select)
}
