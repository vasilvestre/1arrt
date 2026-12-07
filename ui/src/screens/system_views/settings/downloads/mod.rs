//! Where grabs are sent and where finished downloads are picked up.

pub mod automation;
pub mod torrents;

use super::{ChipAction, chips, group, labelled};
use crate::State;
use rune::{El, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

pub fn view(state: &State, kit: &Kit) -> El {
    let mut body = col()
        .w_full()
        .gap(16.0)
        .child(client(state, kit))
        .child(import(state, kit));
    if !state.client_webhook_token.is_empty()
        || !state.client_proxy_url.is_empty()
        || !state.client_proxy_token.is_empty()
    {
        body = body.child(tokens(state, kit));
    }
    body
}

/// The tokens the server handed back once after saving a client.
fn tokens(state: &State, kit: &Kit) -> El {
    let mut list = col().w_full().gap(8.0);
    if !state.client_webhook_token.is_empty() {
        list = list.child(labelled(
            kit,
            "Webhook token",
            text(state.client_webhook_token.clone())
                .font(kit.ty.mono)
                .color(kit.c.text_base)
                .selectable(true),
        ));
    }
    if !state.client_proxy_url.is_empty() {
        list = list.child(labelled(
            kit,
            "Proxy URL",
            text(state.client_proxy_url.clone())
                .font(kit.ty.mono)
                .color(kit.c.text_base)
                .selectable(true),
        ));
    }
    if !state.client_proxy_token.is_empty() {
        list = list.child(labelled(
            kit,
            "Proxy token",
            text(state.client_proxy_token.clone())
                .font(kit.ty.mono)
                .color(kit.c.text_base)
                .selectable(true),
        ));
    }
    list = list.child(
        text("Select the value to copy it. Append ?token=<proxy token> to the proxy URL.")
            .font(kit.ty.small)
            .color(kit.c.text_muted),
    );
    group(
        kit,
        "Client tokens",
        "The webhook token is shown once. The proxy URL accepts the download client's own credentials through it.",
    )
    .child(list)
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
                crate::responses::apply_client_saved(s, &resp);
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
    let mut items: Vec<(String, bool, ChipAction)> = Vec::new();
    for name in &state.download_clients {
        let value = name.clone();
        let active = state.qbit_name.text == *name;
        let press: ChipAction = Box::new(move |s: &mut State| s.qbit_name = TextEdit::new(&value));
        items.push((name.clone(), active, press));
    }
    let mut fields = col().w_full().gap(8.0);
    if !items.is_empty() {
        fields = fields.child(chips(kit, "Saved clients", items));
    }
    fields = fields
        .child(input(
            kit,
            &state.qbit_name,
            |s| &mut s.qbit_name,
            "Client name",
            "qBittorrent",
            false,
        ))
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
        );
    group(kit, "qBittorrent", "Grabbed releases are sent here.")
        .child(fields)
        .child(row().gap(8.0).child(save).child(test))
}

fn client_body(s: &State) -> String {
    let mut body = serde_json::Map::new();
    body.insert(
        "name".to_string(),
        serde_json::json!(s.qbit_name.text.trim()),
    );
    body.insert("url".to_string(), serde_json::json!(s.qbit_url.text.trim()));
    if !s.qbit_user.text.trim().is_empty() {
        body.insert(
            "username".to_string(),
            serde_json::json!(s.qbit_user.text.trim()),
        );
    }
    if !s.qbit_pass.text.is_empty() {
        body.insert("password".to_string(), serde_json::json!(s.qbit_pass.text));
    }
    if !s.qbit_savepath.text.trim().is_empty() {
        body.insert(
            "save_path".to_string(),
            serde_json::json!(s.qbit_savepath.text.trim()),
        );
    }
    if !s.qbit_category.text.trim().is_empty() {
        body.insert(
            "category".to_string(),
            serde_json::json!(s.qbit_category.text.trim()),
        );
    }
    serde_json::Value::Object(body).to_string()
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
