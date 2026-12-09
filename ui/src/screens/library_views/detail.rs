use crate::{LibraryItem, State, components, format_time};
use rune::{Cx, El, SurfaceFit, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

const MODES: [&str; 5] = ["all", "future", "first", "latest", "none"];

/// Mark items watched or not, here and on the server. Unwatching also clears the
/// resume point, so the next Play starts from the beginning.
pub fn mark_watched(state: &mut State, ids: &[String], watched: bool) {
    for item in state
        .library
        .iter_mut()
        .filter(|item| ids.contains(&item.id))
    {
        item.watched = watched;
        item.resume_seconds = 0.0;
        let body = serde_json::json!({"position_seconds": 0.0, "watched": watched}).to_string();
        crate::client::spawn_post_json(&format!("items/{}/playback", item.id), body, |_, _| {});
    }
}

/// The back link above a movie or series page.
pub fn back_button(state: &State, kit: &Kit) -> El {
    let target = state.back_screen;
    let button = Button::new(format!("← {}", crate::i18n::t(state.lang, target.slug())))
        .variant(ButtonVariant::GhostMuted)
        .on_press(move |s: &mut State| s.screen = target)
        .build(kit);
    row().w_full().child(button)
}

/// Play, or resume and restart when the item was started.
pub fn play_buttons(kit: &Kit, item: &LibraryItem) -> El {
    let id = item.id.clone();
    let mut buttons = row().gap(8.0);
    if item.in_progress() {
        buttons = buttons
            .child(
                Button::new(format!("Resume at {}", format_time(item.resume_seconds)))
                    .variant(ButtonVariant::Contrast)
                    .on_press({
                        let id = id.clone();
                        move |s: &mut State| crate::screens::player::open(s, id.clone())
                    })
                    .build(kit),
            )
            .child(
                Button::new("Play from start")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| {
                        crate::screens::player::open_from_start(s, id.clone())
                    })
                    .build(kit),
            );
    } else {
        buttons = buttons.child(
            Button::new("Play")
                .variant(ButtonVariant::Contrast)
                .on_press(move |s: &mut State| crate::screens::player::open(s, id.clone()))
                .build(kit),
        );
    }
    buttons
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let selected = state
        .selected_item
        .as_ref()
        .and_then(|id| state.library.iter().find(|candidate| &candidate.id == id));
    let Some(item) = selected else {
        return col()
            .gap(16.0)
            .child(back_button(state, kit))
            .child(components::empty_state(
                kit,
                "Item not found",
                "It may have been removed by the last scan.",
            ));
    };

    let watched = item.watched;
    let ids = vec![item.id.clone()];
    let toggle_watched = Button::new(if watched {
        "Mark unwatched"
    } else {
        "Mark watched"
    })
    .variant(ButtonVariant::Ghost)
    .on_press(move |s: &mut State| mark_watched(s, &ids, !watched))
    .build(kit);

    let mut facts = row().gap(32.0);
    if item.year.is_some_and(|year| year > 0) {
        facts = facts.child(components::stat(kit, "Year", item.year_label()));
    }
    facts = facts.child(components::stat(kit, "Size", item.size_label()));
    if watched {
        facts = facts.child(components::stat(kit, "Status", "Watched"));
    }

    let mut info = col()
        .grow(1.0)
        .gap(20.0)
        .child(
            text(item.title.clone())
                .font(TextStyle::new(28.0, 600.0).lh(36.0))
                .color(kit.c.text_base),
        )
        .child(facts);
    if let Some(overview) = &state.overview {
        info = info.child(
            text(overview.clone())
                .font(kit.ty.body)
                .color(kit.c.text_muted),
        );
    }
    info = info
        .child(play_buttons(kit, item).child(toggle_watched))
        .child(
            text(item.path.clone())
                .font(kit.ty.small)
                .color(kit.c.text_faint),
        );

    let mut page = col()
        .w_full()
        .gap(24.0)
        .child(back_button(state, kit))
        .child(
            row()
                .w_full()
                .gap(32.0)
                .child(poster(kit, &item.title, state.poster(item)))
                .child(info),
        );
    if state.caps.arr {
        page = page.child(manage_section(kit, item));
    }
    page
}

/// Download settings for the item: which releases the pipeline keeps looking for.
fn manage_section(kit: &Kit, item: &LibraryItem) -> El {
    let mut modes = row().gap(8.0);
    for mode in MODES {
        let id = item.id.clone();
        modes = modes.child(
            Button::new(mode)
                .variant(if mode == item.monitor_mode {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |_: &mut State| {
                    let body = serde_json::json!({"mode": mode}).to_string();
                    let id = id.clone();
                    crate::client::spawn_post_json(
                        &format!("items/{id}/monitor"),
                        body,
                        move |s, resp| {
                            if resp.contains("\"ok\"") {
                                if let Some(item) = s.library.iter_mut().find(|i| i.id == id) {
                                    item.monitor_mode = mode.to_string();
                                }
                                s.status = format!("monitor mode set to {mode}");
                            } else {
                                s.status = format!("monitor update failed: {resp}");
                            }
                        },
                    );
                })
                .build(kit),
        );
    }
    col()
        .w_full()
        .gap(12.0)
        .padding(20.0)
        .radius(kit.radius.lg)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(components::section_title(kit, "Manage"))
        .child(
            text("Monitor mode: which releases the download pipeline keeps looking for.")
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        )
        .child(modes)
}

/// A large poster, over the initial while it loads or when there is none.
pub fn poster(kit: &Kit, title: &str, url: Option<String>) -> El {
    let initial = title
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let picture = el()
        .w(200.0)
        .h(300.0)
        .radius(kit.radius.lg)
        .fill(kit.c.layer_02)
        .border(1.0, kit.c.border_muted)
        .items_center()
        .justify_center()
        .child(
            text(initial)
                .font(TextStyle::new(56.0, 700.0))
                .color(kit.c.text_faint),
        );
    match url {
        Some(url) => picture.web_image_fit(url, SurfaceFit::Fill),
        None => picture,
    }
}
