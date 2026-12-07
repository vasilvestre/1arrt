use crate::{ConfirmationRow, MetadataRow, State};
use rune::{Cx, El, SurfaceFit, col, el, row, text};
use rune_kit::{Badge, Button, ButtonVariant, Divider, Kit, TextInput};

const POSTER_W: f32 = 140.0;
const POSTER_H: f32 = 200.0;

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

    let input = TextInput::new(&state.discover_edit)
        .on_edit(|s: &mut State| &mut s.discover_edit)
        .placeholder("Search TMDB")
        .label("Search")
        .width(None)
        .build(kit);

    let movies = Button::new("Movies")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| search(s, "movie"))
        .build(kit);

    let series = Button::new("Series")
        .variant(ButtonVariant::Outline)
        .on_press(|s: &mut State| search(s, "series"))
        .build(kit);

    let refresh = Button::new("Refresh confirmations")
        .variant(ButtonVariant::Ghost)
        .on_press(|_: &mut State| {
            crate::client::spawn_get("confirmations", |s, body| {
                crate::responses::apply_confirmations(s, &body);
            });
        })
        .build(kit);

    let bar = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .px(16.0)
        .py(16.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(row().grow(1.0).child(input))
        .child(movies)
        .child(series)
        .child(refresh);

    let mut root = col()
        .gap(16.0)
        .child(bar)
        .child(confirmation_section(state, kit));

    if state.discover_results.is_empty() {
        root = root.child(crate::components::empty_state(
            kit,
            "No metadata yet",
            "Search TMDB to browse movie and series posters.",
        ));
    } else {
        let cards = state
            .discover_results
            .iter()
            .map(|item| poster_card(kit, item, &state.discover_kind));
        root = root
            .child(
                text(format!("Results ({})", state.discover_results.len()))
                    .font(kit.ty.ui_medium)
                    .color(kit.c.text_base),
            )
            .child(
                row()
                    .w_full()
                    .max_w(896.0)
                    .flex_wrap()
                    .gap(16.0)
                    .children(cards),
            );
    }

    if !state.status.is_empty() {
        root = root.child(
            text(state.status.clone())
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );
    }

    root
}

fn search(state: &mut State, kind: &'static str) {
    let query = state.discover_edit.text.trim().to_string();
    if query.is_empty() {
        state.status = "Enter a title to search.".to_string();
        return;
    }
    state.status = format!("searching {query}...");
    state.discover_kind = kind.to_string();
    crate::client::spawn_get(
        &format!("metadata/{kind}/search?q={}", urlencode(&query)),
        |s, body| crate::responses::apply_metadata_results(s, &body),
    );
}

fn confirmation_section(state: &State, kit: &Kit) -> El {
    let header = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(
            text("Needs confirmation")
                .font(kit.ty.ui_medium)
                .color(kit.c.text_base),
        )
        .child(Badge::new(state.confirmations.len().to_string()).build(kit));

    let mut panel = col()
        .w_full()
        .gap(12.0)
        .padding(16.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(header);

    if state.confirmations.is_empty() {
        return panel.child(
            text("No files are waiting for a match decision.")
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );
    }

    for (index, item) in state.confirmations.iter().enumerate() {
        if index > 0 {
            panel = panel.child(Divider::horizontal().build(kit));
        }
        panel = panel.child(confirmation_row(kit, item));
    }
    panel
}

fn confirmation_row(kit: &Kit, item: &ConfirmationRow) -> El {
    let title = if item.title.is_empty() {
        item.filename.clone()
    } else {
        item.title.clone()
    };
    let id = item.id;

    let accept = Button::new("Accept")
        .variant(ButtonVariant::Submit)
        .on_press(move |s: &mut State| {
            s.status = format!("accepting confirmation {id}");
            crate::client::spawn_post_json(
                &format!("confirmations/{id}/accept"),
                "{}".to_string(),
                |s, _body| {
                    s.status = "confirmation accepted".to_string();
                    crate::client::spawn_get("confirmations", |s, body| {
                        crate::responses::apply_confirmations(s, &body);
                    });
                },
            );
        })
        .build(kit);

    let dismiss = Button::new("Dismiss")
        .variant(ButtonVariant::Outline)
        .on_press(move |s: &mut State| {
            s.status = format!("dismissing confirmation {id}");
            crate::client::spawn_post_json(
                &format!("confirmations/{id}/dismiss"),
                "{}".to_string(),
                |s, _body| {
                    s.status = "confirmation dismissed".to_string();
                    crate::client::spawn_get("confirmations", |s, body| {
                        crate::responses::apply_confirmations(s, &body);
                    });
                },
            );
        })
        .build(kit);

    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .py(6.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(title)
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_base)
                        .truncate(),
                )
                .child(
                    text(format!(
                        "{} / {} / {:.0}%",
                        item.filename,
                        item.kind,
                        item.confidence * 100.0
                    ))
                    .font(kit.ty.small)
                    .color(kit.c.text_muted)
                    .truncate(),
                ),
        )
        .child(accept)
        .child(dismiss)
}

fn poster_card(kit: &Kit, item: &MetadataRow, kind: &str) -> El {
    let title = item.title.clone();
    let year = item.year;
    let tmdb_id = item.tmdb_id;
    let kind = kind.to_string();
    let add = Button::new("Add")
        .variant(ButtonVariant::Submit)
        .on_press(move |s: &mut State| {
            let body = serde_json::json!({
                "title": title,
                "year": year,
                "kind": kind,
                "tmdb_id": tmdb_id,
            })
            .to_string();
            crate::client::spawn_post_json("items/add", body, |s, resp| {
                s.status = if resp.contains("\"id\"") {
                    "added to library".to_string()
                } else {
                    format!("add failed: {resp}")
                };
            });
        })
        .build(kit);

    let mut poster = el()
        .w(POSTER_W)
        .h(POSTER_H)
        .radius(8.0)
        .fill(kit.c.layer_03)
        .border(1.0, kit.c.border_muted);
    if let Some(url) = &item.poster_url {
        poster = poster.web_image_fit(url, SurfaceFit::Fill);
    }

    let meta = match item.year {
        Some(year) => year.to_string(),
        None => "Unknown year".to_string(),
    };

    col()
        .w(POSTER_W)
        .gap(8.0)
        .child(poster)
        .child(
            text(item.title.clone())
                .font(kit.ty.text_small_medium)
                .color(kit.c.text_base)
                .truncate(),
        )
        .child(
            text(meta)
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_muted)
                .truncate(),
        )
        .child(add)
}

fn urlencode(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_alphanumeric() {
                character.to_string()
            } else {
                format!("%{:02X}", character as u32)
            }
        })
        .collect()
}
