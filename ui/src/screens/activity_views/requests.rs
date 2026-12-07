use crate::{RequestRow, State};
use rune::{Color, Cx, El, TextStyle, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Divider, Kit, SegmentedControl, TextInput};

fn pill(kit: &Kit, label: &str, fill: Color, ink: Color) -> El {
    row()
        .h(18.0)
        .px(6.0)
        .gap(4.0)
        .center()
        .radius(9.0)
        .fill(fill)
        .child(text(label.to_string()).font(kit.ty.small_medium).color(ink))
}

fn status_label(status: &str) -> String {
    match status {
        "pending" => "Pending",
        "approved" => "Approved",
        "declined" => "Declined",
        "available" => "Available",
        other => other,
    }
    .to_string()
}

fn status_badge(kit: &Kit, status: &str) -> El {
    let label = status_label(status);
    match status {
        "pending" => pill(kit, &label, kit.c.warning.bg, kit.c.warning.fg),
        "declined" => pill(kit, &label, kit.c.danger.bg, kit.c.danger.fg),
        "available" => pill(kit, &label, kit.c.info.bg, kit.c.info.fg),
        _ => pill(kit, &label, kit.c.success.bg, kit.c.success.fg),
    }
}

fn kind_label(kind: &str) -> &'static str {
    if kind == "series" { "Series" } else { "Movie" }
}

fn request_row(kit: &Kit, item: &RequestRow) -> El {
    let id = item.id;
    let year = item
        .year
        .map(|year| year.to_string())
        .unwrap_or_else(|| "No year".to_string());
    let meta = format!("{} - {}", year, kind_label(&item.kind));

    let approve = Button::new("Approve")
        .variant(ButtonVariant::Submit)
        .on_press(move |s: &mut State| {
            s.status = format!("approving request {id}");
            crate::client::spawn_post_json(
                &format!("requests/{id}/approve"),
                "{}".to_string(),
                |s, _body| {
                    s.status = "request approved".to_string();
                    crate::client::spawn_get("requests", |s, body| {
                        crate::responses::apply_requests(s, &body);
                    });
                },
            );
        })
        .build(kit);

    let decline = Button::new("Decline")
        .variant(ButtonVariant::Outline)
        .on_press(move |s: &mut State| {
            s.status = format!("declining request {id}");
            crate::client::spawn_post_json(
                &format!("requests/{id}/decline"),
                "{}".to_string(),
                |s, _body| {
                    s.status = "request declined".to_string();
                    crate::client::spawn_get("requests", |s, body| {
                        crate::responses::apply_requests(s, &body);
                    });
                },
            );
        })
        .build(kit);

    row()
        .w_full()
        .gap(16.0)
        .items_center()
        .px(16.0)
        .py(8.0)
        .hover_fill(kit.c.layer_02)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(item.title.clone())
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_base)
                        .truncate(),
                )
                .child(text(meta).font(kit.ty.small).color(kit.c.text_muted)),
        )
        .child(status_badge(kit, &item.status))
        .child(approve)
        .child(decline)
}

fn empty_state(kit: &Kit) -> El {
    col()
        .w_full()
        .items_center()
        .gap(4.0)
        .padding(32.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(
            text("No requests yet")
                .font(kit.ty.ui_medium)
                .color(kit.c.text_base),
        )
        .child(
            text("Submit a title above to ask for it to be added.")
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        )
}

fn response_error(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|value| value["error"].as_str().map(str::to_string))
        .unwrap_or_else(|| "check the server logs".to_string())
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

    let title_field = TextInput::new(&state.request_title)
        .on_edit(|s: &mut State| &mut s.request_title)
        .label("Title")
        .placeholder("Movie or series title")
        .width(None)
        .on_edit(|s: &mut State| &mut s.request_title)
        .build(kit);
    let year_field = TextInput::new(&state.request_year)
        .on_edit(|s: &mut State| &mut s.request_year)
        .label("Year")
        .placeholder("2026")
        .width(Some(120.0))
        .on_edit(|s: &mut State| &mut s.request_year)
        .build(kit);

    let selected = if state.request_kind == "series" { 1 } else { 0 };
    let kind = SegmentedControl::new(&["Movie", "Series"], Some(selected))
        .label("Type")
        .width(Some(200.0))
        .on_pick(|s: &mut State, index: usize, _: &mut Tx| {
            s.request_kind = if index == 1 {
                "series".to_string()
            } else {
                "movie".to_string()
            };
        })
        .build(kit);

    let submit = Button::new("Submit request")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| {
            let title = s.request_title.text.trim().to_string();
            if title.is_empty() {
                s.status = "Add a title first.".to_string();
                return;
            }
            let year_text = s.request_year.text.trim().to_string();
            let year = if year_text.is_empty() {
                None
            } else {
                match year_text.parse::<i32>() {
                    Ok(year) => Some(year),
                    Err(_) => {
                        s.status = "Year must be a number.".to_string();
                        return;
                    }
                }
            };
            let body = serde_json::json!({
                "title": title,
                "year": year,
                "kind": s.request_kind,
            })
            .to_string();
            s.status = "submitting request...".to_string();
            crate::client::spawn_post_json("requests", body, |s, resp| {
                let created = serde_json::from_str::<serde_json::Value>(&resp)
                    .ok()
                    .is_some_and(|value| value["id"].as_i64().is_some());
                if created {
                    s.status = "request submitted".to_string();
                    s.request_title = rune::TextEdit::new("");
                    s.request_year = rune::TextEdit::new("");
                    crate::client::spawn_get("requests", |s, body| {
                        crate::responses::apply_requests(s, &body);
                    });
                } else {
                    s.status = format!("request failed: {}", response_error(&resp));
                }
            });
        })
        .build(kit);

    let mut footer = row().w_full().items_center().child(submit);
    if !state.status.is_empty() {
        footer = footer.justify_between().child(
            text(state.status.clone())
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );
    }

    let form = col()
        .w_full()
        .max_w(560.0)
        .gap(16.0)
        .padding(16.0)
        .radius(kit.radius.lg)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(
            col()
                .gap(4.0)
                .child(
                    text("New request")
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    text("Ask for a movie or series to be added.")
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                ),
        )
        .child(title_field)
        .child(row().gap(16.0).items_end().child(year_field).child(kind))
        .child(footer);

    let mut list = col()
        .w_full()
        .clip_rounded(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted);

    if state.requests.is_empty() {
        list = list.child(empty_state(kit));
    } else {
        for (index, item) in state.requests.iter().enumerate() {
            if index > 0 {
                list = list.child(Divider::horizontal().build(kit));
            }
            list = list.child(request_row(kit, item));
        }
    }

    let heading = TextStyle {
        size: 15.0,
        line_height: 20.0,
        ..kit.ty.ui_medium
    };

    col()
        .gap(16.0)
        .child(form)
        .child(
            text(format!("Requests ({})", state.requests.len()))
                .font(heading)
                .color(kit.c.text_base),
        )
        .child(list)
}
