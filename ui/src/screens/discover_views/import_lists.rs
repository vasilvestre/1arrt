use crate::{State, components};
use rune::{Cx, El, TextStyle, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Kit, TextInput};

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

    let name_field = TextInput::new(&state.import_list_name)
        .on_edit(|s: &mut State| &mut s.import_list_name)
        .label("Name")
        .placeholder("My watchlist")
        .width(None)
        .build(kit);
    let url_field = TextInput::new(&state.import_list_url)
        .on_edit(|s: &mut State| &mut s.import_list_url)
        .label("URL")
        .placeholder("https://example.com/list.json")
        .width(None)
        .build(kit);
    let add = Button::new("Add list")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| {
            let name = s.import_list_name.text.trim().to_string();
            let url = s.import_list_url.text.trim().to_string();
            if name.is_empty() || url.is_empty() {
                s.status = "Name and URL are required.".to_string();
                return;
            }
            let body = serde_json::json!({
                "name": name,
                "kind": s.import_list_kind,
                "url": url,
            })
            .to_string();
            crate::client::spawn_post_json("import-lists", body, |s, resp| {
                s.status = format!("import list: {resp}");
                crate::client::spawn_get("import-lists", |s, body| {
                    crate::responses::apply_import_lists(s, &body);
                });
            });
        })
        .build(kit);

    let mut list = col().w_full().gap(8.0);
    if state.import_lists.is_empty() {
        list = list.child(components::empty_state(
            kit,
            "No import lists",
            "Add a list above to import titles as requests.",
        ));
    } else {
        for entry in &state.import_lists {
            let id = entry.id;
            let sync = Button::new("Sync")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| {
                    crate::client::spawn_post_json(
                        &format!("import-lists/{id}/sync"),
                        "{}".to_string(),
                        |s, resp| {
                            s.status = format!("sync: {resp}");
                        },
                    );
                })
                .build(kit);
            list = list.child(
                row()
                    .w_full()
                    .gap(12.0)
                    .center_y()
                    .px(12.0)
                    .py(8.0)
                    .radius(kit.radius.sm)
                    .fill(kit.c.layer_03)
                    .border(1.0, kit.c.border_base)
                    .child(
                        col()
                            .grow(1.0)
                            .gap(2.0)
                            .child(
                                text(entry.name.clone())
                                    .font(kit.ty.body_medium)
                                    .color(kit.c.text_base),
                            )
                            .child(
                                text(entry.kind.clone())
                                    .font(kit.ty.small)
                                    .color(kit.c.text_muted),
                            ),
                    )
                    .child(sync),
            );
        }
    }

    col()
        .w_full()
        .gap(16.0)
        .child(
            text("Import Lists".to_string())
                .font(TextStyle::new(20.0, 600.0).lh(26.0))
                .color(kit.c.text_base),
        )
        .child(col().gap(8.0).child(name_field).child(url_field).child(add))
        .child(list)
        .child(
            Badge::new(state.import_lists.len().to_string())
                .variant(BadgeVariant::Accent)
                .build(kit),
        )
}
