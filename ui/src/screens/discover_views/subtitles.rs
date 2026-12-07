use crate::{State, components};
use rune::{Cx, El, TextStyle, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Kit, TextInput};

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let query_field = TextInput::new(&state.subtitle_query)
        .on_edit(|s: &mut State| &mut s.subtitle_query)
        .label("Search subtitles")
        .placeholder("Movie title")
        .width(None)
        .build(kit);
    let search = Button::new("Search OpenSubtitles")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| {
            let q = s.subtitle_query.text.trim().to_string();
            if q.is_empty() {
                s.status = "Enter a title to search.".to_string();
                return;
            }
            let encoded: String = q
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() {
                        c.to_string()
                    } else {
                        format!("%{:02X}", c as u32)
                    }
                })
                .collect();
            crate::client::spawn_get(
                &format!("subtitles/search?q={encoded}&lang=en"),
                |s, body| crate::responses::apply_subtitle_results(s, &body),
            );
        })
        .build(kit);

    let mut results = col().w_full().gap(8.0);
    if state.subtitle_results.is_empty() {
        results = results.child(components::empty_state(
            kit,
            "No provider results",
            "Search OpenSubtitles to download a sidecar.",
        ));
    } else {
        let item_id = state.library.first().map(|i| i.id.clone());
        for hit in &state.subtitle_results {
            let file_id = hit.file_id;
            let language = hit.language.clone();
            let item_id = item_id.clone();
            let download = Button::new("Download")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| {
                    let Some(id) = item_id.clone() else {
                        s.status = "No library item selected.".to_string();
                        return;
                    };
                    let body = serde_json::json!({
                        "item_id": id,
                        "file_id": file_id,
                        "language": language,
                    })
                    .to_string();
                    crate::client::spawn_post_json("subtitles/download", body, |s, resp| {
                        s.status = format!("subtitle: {resp}");
                    });
                })
                .build(kit);
            results = results.child(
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
                                text(if hit.title.is_empty() {
                                    format!("File {}", hit.file_id)
                                } else {
                                    hit.title.clone()
                                })
                                .font(kit.ty.body_medium)
                                .color(kit.c.text_base),
                            )
                            .child(
                                text(format!("{} · {} downloads", hit.language, hit.downloads))
                                    .font(kit.ty.small)
                                    .color(kit.c.text_muted),
                            ),
                    )
                    .child(download),
            );
        }
    }

    let mut list = col().w_full().gap(8.0);
    for (i, s) in state.subtitles.iter().enumerate() {
        list = list.child(
            row()
                .w_full()
                .px(12.0)
                .py(8.0)
                .radius(kit.radius.sm)
                .fill(kit.c.layer_03)
                .border(1.0, kit.c.border_base)
                .child(
                    text(format!("{}. {}", i + 1, s))
                        .font(kit.ty.small)
                        .color(kit.c.text_base),
                ),
        );
    }

    col()
        .w_full()
        .gap(16.0)
        .child(
            text("Subtitles".to_string())
                .font(TextStyle::new(20.0, 600.0).lh(26.0))
                .color(kit.c.text_base),
        )
        .child(col().gap(8.0).child(query_field).child(row().child(search)))
        .child(results)
        .child(
            text("Detected sidecars".to_string())
                .font(kit.ty.body_medium)
                .color(kit.c.text_base),
        )
        .child(list)
        .child(
            Badge::new(state.subtitles.len().to_string())
                .variant(BadgeVariant::Accent)
                .build(kit),
        )
}
