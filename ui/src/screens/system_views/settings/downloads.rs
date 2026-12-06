//! Where grabs are sent and where finished downloads are picked up.

use super::{group, labelled};
use crate::State;
use rune::{El, TextEdit, col, row};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

pub fn view(state: &State, kit: &Kit) -> El {
    col()
        .w_full()
        .gap(16.0)
        .child(client(state, kit))
        .child(import(state, kit))
}

fn input(
    kit: &Kit,
    edit: &TextEdit,
    lens: fn(&mut State) -> &mut TextEdit,
    label: &str,
    placeholder: &str,
    secure: bool,
) -> El {
    let mut input = TextInput::new(edit)
        .on_edit(lens)
        .label(label)
        .placeholder(placeholder)
        .width(None);
    if secure {
        input = input.secure();
    }
    labelled(kit, label, input.build(kit))
}

/// The qBittorrent connection.
pub fn client(state: &State, kit: &Kit) -> El {
    let save = Button::new("Save client")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| {
            crate::client::spawn_post_json("download-clients", client_body(s), |s, resp| {
                s.status = if resp.contains("\"ok\"") {
                    "Download client saved.".to_string()
                } else {
                    format!("Could not save: {resp}")
                };
            });
        })
        .build(kit);
    let test = Button::new("Test connection")
        .variant(ButtonVariant::Outline)
        .on_press(|s: &mut State| {
            crate::client::spawn_post_json("download-clients/test", client_body(s), |s, resp| {
                s.status = if resp.contains("\"ok\"") {
                    "qBittorrent answered.".to_string()
                } else {
                    format!("qBittorrent did not answer: {resp}")
                };
            });
        })
        .build(kit);
    group(kit, "qBittorrent", "Grabbed releases are sent here.")
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(input(
                    kit,
                    &state.qbit_url,
                    |s| &mut s.qbit_url,
                    "Web UI address",
                    "http://127.0.0.1:8080",
                    false,
                ))
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(col().grow(1.0).child(input(
                            kit,
                            &state.qbit_user,
                            |s| &mut s.qbit_user,
                            "Username",
                            "admin",
                            false,
                        )))
                        .child(col().grow(1.0).child(input(
                            kit,
                            &state.qbit_pass,
                            |s| &mut s.qbit_pass,
                            "Password",
                            "password",
                            true,
                        ))),
                )
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(col().grow(1.0).child(input(
                            kit,
                            &state.qbit_savepath,
                            |s| &mut s.qbit_savepath,
                            "Save path (as qBittorrent sees it)",
                            "/downloads",
                            false,
                        )))
                        .child(col().grow(1.0).child(input(
                            kit,
                            &state.qbit_category,
                            |s| &mut s.qbit_category,
                            "Category",
                            "onerarrt",
                            false,
                        ))),
                ),
        )
        .child(row().gap(8.0).child(save).child(test))
}

fn client_body(s: &State) -> String {
    serde_json::json!({
        "name": "qBittorrent",
        "kind": "qbittorrent",
        "url": s.qbit_url.text.trim(),
        "username": s.qbit_user.text.trim(),
        "password": s.qbit_pass.text.trim(),
        "save_path": s.qbit_savepath.text.trim(),
        "category": s.qbit_category.text.trim(),
    })
    .to_string()
}

fn import(state: &State, kit: &Kit) -> El {
    let save = Button::new("Save folder")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| {
            let body = serde_json::json!(s.completed_dir.text.trim()).to_string();
            crate::client::spawn_post_json("settings/completed-downloads", body, |s, resp| {
                s.status = format!("Completed downloads folder: {resp}");
            });
        })
        .build(kit);
    let scan = Button::new("Import now")
        .variant(ButtonVariant::Outline)
        .on_press(|s: &mut State| {
            crate::client::spawn_post_json("import/scan", "{}".to_string(), |s, resp| {
                s.status = format!("Import: {resp}");
            });
        })
        .build(kit);
    group(
        kit,
        "Import",
        "Finished downloads in this folder are renamed and moved into the libraries.",
    )
    .child(input(
        kit,
        &state.completed_dir,
        |s| &mut s.completed_dir,
        "Completed downloads folder",
        "/downloads/complete",
        false,
    ))
    .child(row().gap(8.0).child(save).child(scan))
}
