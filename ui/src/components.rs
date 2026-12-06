//! Shared presentation helpers for screen views.

use crate::theme::tokens as t;
use rune::{El, SurfaceFit, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

/// A page title with an optional subtitle, used at the top of every screen.
pub fn page_header(kit: &Kit, title: impl Into<String>, subtitle: impl Into<String>) -> El {
    let subtitle = subtitle.into();
    let title_font = TextStyle::new(24.0, 600.0).lh(32.0);

    let mut header = col()
        .gap(t::SPACE_1)
        .child(text(title).font(title_font).color(kit.c.text_base));
    if !subtitle.is_empty() {
        header = header.child(text(subtitle).font(kit.ty.body).color(kit.c.text_muted));
    }
    header
}

/// A section heading inside a page.
pub fn section_title(kit: &Kit, title: impl Into<String>) -> El {
    let font = TextStyle::new(16.0, 600.0).lh(22.0);
    text(title).font(font).color(kit.c.text_base)
}

/// A bordered panel shown when a view has nothing to list.
pub fn empty_state(kit: &Kit, title: impl Into<String>, message: impl Into<String>) -> El {
    col()
        .w_full()
        .padding(t::SPACE_4)
        .gap(t::SPACE_1)
        .center()
        .fill(kit.c.layer_01)
        .radius(kit.radius.lg)
        .child(text(title).font(kit.ty.body_medium).color(kit.c.text_base))
        .child(text(message).font(kit.ty.small).color(kit.c.text_muted))
}

/// A label and value pair for small dashboard figures.
pub fn stat(kit: &Kit, label: impl Into<String>, value: impl Into<String>) -> El {
    let value_font = TextStyle::new(20.0, 600.0).lh(28.0);
    col()
        .gap(2.0)
        .child(text(label).font(kit.ty.small).color(kit.c.text_muted))
        .child(text(value).font(value_font).color(kit.c.text_base))
}

/// A one point horizontal rule.
pub fn divider(kit: &Kit) -> El {
    el().w_full().h(1.0).fill(kit.c.border_muted)
}

/// Keep `el` in the tree only when this build serves the feature behind it.
///
/// Screens use this for cards whose routes the server does not register, such
/// as indexers and download clients in a `media` build.
pub fn if_cap(show: bool, el: El) -> El {
    if show { el } else { col() }
}

/// A full-width notice offering a page reload, shown when the server restarted
/// or was updated underneath the open UI.
pub fn reload_banner<S: 'static>(kit: &Kit, on_reload: impl Fn(&mut S) + 'static) -> El {
    let reload = Button::new("Reload")
        .variant(ButtonVariant::Submit)
        .on_press(on_reload)
        .build(kit);
    row()
        .w_full()
        .gap(12.0)
        .padding(t::SPACE_2)
        .radius(kit.radius.md)
        .fill(kit.c.layer_02)
        .border(1.0, kit.c.border_base)
        .role("status")
        .child(
            text("The server was restarted or updated. Reload to get the latest version and data.")
                .font(kit.ty.body)
                .color(kit.c.text_base),
        )
        .child(reload)
}

/// Width of a poster tile on Home and Library; the picture is 2:3.
pub const CARD_W: f32 = 140.0;

/// A poster tile: the `poster` picture over a placeholder showing the title's initial,
/// the title, and a caption such as the year or where to resume. Pressing it runs `on_press`. A
/// `selected` tile gets an accent border, for bulk selection.
pub fn media_card<S: 'static>(
    kit: &Kit,
    title: &str,
    caption: impl Into<String>,
    selected: bool,
    poster: Option<&str>,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let initial = title
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let mut picture = el()
        .w(CARD_W)
        .h(CARD_W * 1.5)
        .radius(kit.radius.lg)
        .fill(kit.c.layer_03)
        .border(
            2.0,
            if selected {
                kit.c.bg_accent
            } else {
                kit.c.border_muted
            },
        )
        .items_center()
        .justify_center()
        .child(
            text(initial)
                .font(TextStyle::new(40.0, 700.0))
                .color(kit.c.text_faint),
        );
    // The picture sits above the letter, which shows while it loads or when there is none.
    if let Some(url) = poster {
        picture = picture.web_image_fit(url, SurfaceFit::Fill);
    }
    col()
        .w(CARD_W)
        .gap(6.0)
        .role("button")
        .label(title.to_string())
        .on_press(on_press)
        .child(picture)
        .child(
            text(title.to_string())
                .font(kit.ty.text_small_medium)
                .color(kit.c.text_base)
                .truncate(),
        )
        .child(
            text(caption.into())
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_muted)
                .truncate(),
        )
}

/// A titled row of cards that wraps onto more lines.
pub fn shelf(kit: &Kit, title: &str, cards: Vec<El>) -> El {
    col()
        .w_full()
        .gap(12.0)
        .child(section_title(kit, title))
        .child(row().w_full().flex_wrap().gap(16.0).children(cards))
}
