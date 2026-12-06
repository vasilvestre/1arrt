//! The folders scanned for each kind of media.

use super::{group, labelled};
use crate::State;
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

/// Each root: label, placeholder, and the field it edits.
type Root = (
    &'static str,
    &'static str,
    fn(&State) -> &rune::TextEdit,
    fn(&mut State) -> &mut rune::TextEdit,
);

const ROOTS: [Root; 5] = [
    (
        "Movies",
        "/media/movies",
        |s| &s.root_movies,
        |s| &mut s.root_movies,
    ),
    (
        "TV / Series",
        "/media/tv",
        |s| &s.root_tv,
        |s| &mut s.root_tv,
    ),
    (
        "Anime",
        "/media/anime",
        |s| &s.root_anime,
        |s| &mut s.root_anime,
    ),
    (
        "Music",
        "/media/music",
        |s| &s.root_music,
        |s| &mut s.root_music,
    ),
    (
        "Trash (deleted files go here)",
        "/media/.trash",
        |s| &s.root_trash,
        |s| &mut s.root_trash,
    ),
];

pub fn view(state: &State, kit: &Kit) -> El {
    let save = Button::new("Save folders")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| save(s))
        .build(kit);
    let scan = Button::new("Scan library")
        .variant(ButtonVariant::Outline)
        .on_press(|s: &mut State| scan(s))
        .build(kit);
    let mut space = col().gap(2.0);
    for line in &state.free_space {
        space = space.child(
            text(line.clone())
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );
    }
    col()
        .w_full()
        .gap(16.0)
        .child(
            group(kit, "Folders", "Leave a kind empty if you do not keep it.")
                .child(folders(state, kit))
                .child(row().gap(8.0).child(save).child(scan)),
        )
        .child(
            group(kit, "Free space", "").child(if state.free_space.is_empty() {
                text("Unavailable")
                    .font(kit.ty.small)
                    .color(kit.c.text_muted)
            } else {
                space
            }),
        )
}

/// One field per media kind.
pub fn folders(state: &State, kit: &Kit) -> El {
    let mut fields = col().w_full().gap(8.0);
    for (label, placeholder, get, edit) in ROOTS {
        fields = fields.child(labelled(
            kit,
            label,
            TextInput::new(get(state))
                .on_edit(edit)
                .label(label)
                .placeholder(placeholder)
                .width(None)
                .build(kit),
        ));
    }
    fields
}

pub fn save(state: &mut State) {
    let body = serde_json::json!({
        "movies": state.root_movies.text.trim(),
        "tv": state.root_tv.text.trim(),
        "anime": state.root_anime.text.trim(),
        "music": state.root_music.text.trim(),
        "trash": state.root_trash.text.trim(),
    })
    .to_string();
    crate::client::spawn_post_json("roots", body, |s, resp| {
        s.status = if resp.contains("error") {
            format!("Could not save the folders: {resp}")
        } else {
            "Folders saved.".to_string()
        };
    });
}

pub fn scan(state: &mut State) {
    state.status = "Scanning…".to_string();
    crate::client::spawn_post_json("scan", "{}".to_string(), |s, resp| {
        s.status = format!("Scan: {resp}");
        crate::reload_library();
    });
}
