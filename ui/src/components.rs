//! Shared presentation helpers for screen views.

use crate::theme::tokens as t;
use rune::{Color, El, IntoTextStr, Pixels, SurfaceFit, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

/// A page title with an optional subtitle, used at the top of every screen.
pub fn page_header(kit: &Kit, title: impl IntoTextStr, subtitle: impl IntoTextStr) -> El {
    let subtitle = subtitle.into_text_str();
    let title_font = TextStyle::new(24.0, 600.0).lh(32.0);

    let mut header = col()
        .gap(t::SPACE_1)
        .child(text(title).font(title_font).color(kit.c.text_base));
    if !subtitle.as_str().is_empty() {
        header = header.child(text(subtitle).font(kit.ty.body).color(kit.c.text_muted));
    }
    header
}

/// A section heading inside a page.
pub fn section_title(kit: &Kit, title: impl IntoTextStr) -> El {
    let font = TextStyle::new(16.0, 600.0).lh(22.0);
    text(title).font(font).color(kit.c.text_base)
}

/// A bordered panel shown when a view has nothing to list.
pub fn empty_state(kit: &Kit, title: impl IntoTextStr, message: impl IntoTextStr) -> El {
    col()
        .w_full()
        .py(40.0)
        .px(t::SPACE_4)
        .gap(t::SPACE_1)
        .center()
        .border(1.0, kit.c.border_muted)
        .radius(kit.radius.lg)
        .child(text(title).font(kit.ty.body_medium).color(kit.c.text_base))
        .child(text(message).font(kit.ty.small).color(kit.c.text_muted))
}

/// A label and value pair for small dashboard figures.
pub fn stat(kit: &Kit, label: impl IntoTextStr, value: impl IntoTextStr) -> El {
    let value_font = TextStyle::new(20.0, 600.0).lh(28.0);
    col()
        .gap(2.0)
        .child(text(label).font(kit.ty.small).color(kit.c.text_muted))
        .child(text(value).font(value_font).color(kit.c.text_base))
}

/// A small pill for a genre, a country or a tag.
pub fn chip(kit: &Kit, label: impl IntoTextStr) -> El {
    el().px(10.0)
        .py(4.0)
        .radius(999.0)
        .fill(kit.c.layer_02)
        .child(text(label).font(kit.ty.small).color(kit.c.text_muted))
}

/// Width of a person card in [`person_card`].
pub const PERSON_W: f32 = 96.0;

/// An actor or a crew member: their photo, name and role.
pub fn person_card(kit: &Kit, name: &str, role: &str, photo: Option<String>) -> El {
    let initial = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let mut picture = el()
        .w(PERSON_W)
        .h(PERSON_W * 1.33)
        .radius(kit.radius.md)
        .fill(kit.c.layer_03)
        .border(1.0, kit.c.border_muted)
        .items_center()
        .justify_center()
        .child(
            text(initial)
                .font(TextStyle::new(28.0, 700.0))
                .color(kit.c.text_faint),
        );
    if let Some(url) = photo {
        picture = picture.web_image_fit(url, SurfaceFit::Fill);
    }
    let mut card = col().w(PERSON_W).gap(6.0).child(picture).child(
        text(name.to_string())
            .font(kit.ty.text_small_medium)
            .color(kit.c.text_base)
            .truncate(),
    );
    if !role.is_empty() {
        card = card.child(
            text(role.to_string())
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_muted)
                .truncate(),
        );
    }
    card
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

/// A full-width message about what just happened or what failed: the last server answer,
/// kept on screen instead of flashing by, with a button to dismiss it.
pub fn status_banner<S: 'static>(
    kit: &Kit,
    lang: crate::i18n::Lang,
    message: &str,
    on_dismiss: impl Fn(&mut S) + 'static,
) -> El {
    row()
        .w_full()
        .gap(12.0)
        .padding(t::SPACE_2)
        .radius(kit.radius.md)
        .fill(kit.c.layer_02)
        .border(1.0, kit.c.border_base)
        .role("status")
        .label(message.to_string())
        .child(
            text(message.to_string())
                .grow(1.0)
                .min_w(0.0)
                .font(kit.ty.body)
                .color(kit.c.text_base)
                .wrap(),
        )
        .child(
            Button::new(crate::i18n::t(lang, "Copy"))
                .variant(ButtonVariant::Ghost)
                .on_press({
                    let message = message.to_string();
                    move |_s: &mut S| crate::client::copy_text(&message)
                })
                .build(kit),
        )
        .child(
            Button::new(crate::i18n::t(lang, "Dismiss"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(on_dismiss)
                .build(kit),
        )
}

/// A quiet grey block standing in for text that is still on its way. Three of these
/// read as a paragraph, so the page does not jump when the real text lands.
pub fn skeleton(kit: &Kit, width: f32, height: f32) -> El {
    el().w(width)
        .h(height)
        .radius(kit.radius.sm)
        .fill(kit.c.layer_02)
        .role("presentation")
}

/// A paragraph that has not arrived yet: a wide line, a wide line, a short one.
pub fn skeleton_lines(kit: &Kit, lines: usize) -> El {
    let mut column = col().w_full().gap(8.0);
    for i in 0..lines {
        let width = if i + 1 == lines { 0.55 } else { 0.95 };
        column = column.child(
            row()
                .w_full()
                .child(skeleton(kit, 420.0 * width, 14.0))
                .child(el().grow(1.0)),
        );
    }
    column
}

/// A problem the user has to act on, shown until it is fixed. Not dismissible: a
/// failure the user swipes away is a failure nobody reads.
pub fn attention_banner<S: 'static>(
    kit: &Kit,
    lang: crate::i18n::Lang,
    message: &str,
    action_label: &str,
    on_action: impl Fn(&mut S) + 'static,
) -> El {
    row()
        .w_full()
        .gap(12.0)
        .padding(t::SPACE_2)
        .radius(kit.radius.md)
        .fill(kit.c.layer_02)
        .border(1.0, kit.c.danger.fg)
        .role("alert")
        .label(message.to_string())
        .child(
            text(message.to_string())
                .grow(1.0)
                .min_w(0.0)
                .font(kit.ty.body)
                .color(kit.c.text_base)
                .wrap(),
        )
        .child(
            Button::new(crate::i18n::t(lang, "Copy"))
                .variant(ButtonVariant::GhostMuted)
                .on_press({
                    let message = message.to_string();
                    move |_s: &mut S| crate::client::copy_text(&message)
                })
                .build(kit),
        )
        .child(
            Button::new(action_label.to_string())
                .variant(ButtonVariant::Ghost)
                .on_press(on_action)
                .build(kit),
        )
}

/// Width of a poster tile on Home and Library; the picture is 2:3.
pub const CARD_W: f32 = 140.0;

/// How much a tile grows under the pointer, as streaming apps lift the poster you point at.
pub const CARD_HOVER_SCALE: f32 = 1.06;

/// The soft drop shadow under posters and the hero, so they float above the page.
fn lift(el: El) -> El {
    el.shadow(8.0, 24.0, Color::BLACK.alpha(0.35))
}

/// A poster tile: the `poster` picture over a placeholder showing the title's initial,
/// the title, and a caption such as the year or where to resume. Pressing it runs `on_press`.
/// It lifts under the pointer and sinks while pressed. A `selected` tile gets an accent
/// border, for bulk selection; an unselected one has no border, like a streaming app's posters.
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
    let mut picture = lift(
        el().w(CARD_W)
            .h(CARD_W * 1.5)
            .radius(kit.radius.lg)
            .clip_rounded(kit.radius.lg)
            .fill(kit.c.layer_02)
            .linear_gradient(
                std::f32::consts::PI,
                [(0.0, kit.c.layer_03), (1.0, kit.c.layer_01)],
            )
            .items_center()
            .justify_center()
            .child(
                text(initial)
                    .font(TextStyle::new(40.0, 700.0))
                    .color(kit.c.text_faint),
            ),
    );
    if selected {
        picture = picture.border(2.0, kit.c.bg_accent);
    }
    // The picture sits above the letter, which shows while it loads or when there is none.
    if let Some(url) = poster {
        picture = picture.web_image_fit(url, SurfaceFit::Fill);
    }
    col()
        .w(CARD_W)
        .gap(8.0)
        .role("button")
        .label(title.to_string())
        .hover_scale(CARD_HOVER_SCALE)
        .press_scale(0.97)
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

/// Height of [`hero_banner`].
pub const HERO_H: f32 = 420.0;

/// A streaming-style hero: a wide backdrop with the title, a caption and Play / More info
/// buttons laid over its lower left, on a scrim that darkens toward the text.
///
/// `backdrop` is canvas [`Pixels`] (`ImageCache::url`), not `web_image`: a web image is a DOM
/// layer that paints above the canvas, so nothing could sit on top of it.
pub fn hero_banner<S: 'static>(
    kit: &Kit,
    title: &str,
    caption: impl Into<String>,
    backdrop: Option<&Pixels>,
    on_play: impl Fn(&mut S) + 'static,
    on_info: impl Fn(&mut S) + 'static,
) -> El {
    let mut stage = lift(
        col()
            .w_full()
            .h(HERO_H)
            .radius(kit.radius.lg)
            .clip_rounded(kit.radius.lg)
            .fill(kit.c.layer_02)
            // Shown until the backdrop arrives, or when there is none.
            .linear_gradient(
                2.2,
                [
                    (0.0, kit.c.bg_accent),
                    (0.6, kit.c.layer_02),
                    (1.0, kit.c.bg_base),
                ],
            ),
    );
    if let Some(pixels) = backdrop {
        stage = stage.pixels_fit(pixels, SurfaceFit::Fill);
    }
    let shade = kit.c.bg_base;
    let clear = shade.alpha(0.0);
    // Left to right, then bottom to top: the text corner is the darkest, the picture's
    // upper right stays clear.
    let scrim = col()
        .w_full()
        .grow(1.0)
        .linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [
                (0.0, shade.alpha(0.85)),
                (0.55, shade.alpha(0.35)),
                (1.0, clear),
            ],
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .justify_end()
                .gap(t::SPACE_2)
                .padding(t::SPACE_4)
                .linear_gradient(
                    0.0,
                    [
                        (0.0, shade.alpha(0.9)),
                        (0.45, shade.alpha(0.2)),
                        (1.0, clear),
                    ],
                )
                .child(
                    text(title.to_string())
                        .font(TextStyle::new(40.0, 800.0).lh(46.0))
                        .color(Color::WHITE)
                        .text_shadow(0.0, 2.0, 12.0, Color::BLACK.alpha(0.5))
                        .max_lines(2),
                )
                .child(
                    text(caption.into())
                        .font(kit.ty.body)
                        .color(Color::WHITE.alpha(0.8))
                        .max_lines(2),
                )
                .child(
                    row()
                        .gap(t::SPACE_1)
                        .child(
                            Button::new("Play")
                                .variant(ButtonVariant::Submit)
                                .on_press(on_play)
                                .build(kit),
                        )
                        .child(
                            Button::new("More info")
                                .variant(ButtonVariant::Neutral)
                                .on_press(on_info)
                                .build(kit),
                        ),
                ),
        );
    stage.child(scrim)
}

/// Shelf heading: the title large and bold, the count beside it in a quiet tone.
fn shelf_heading(kit: &Kit, title: &str, count: Option<usize>) -> El {
    let mut heading = row().gap(t::SPACE_1).items_center().child(
        text(title.to_string())
            .font(TextStyle::new(20.0, 700.0).lh(28.0))
            .color(kit.c.text_base),
    );
    if let Some(count) = count {
        heading = heading.child(
            text(count.to_string())
                .font(kit.ty.small)
                .color(kit.c.text_faint),
        );
    }
    heading
}

/// One horizontal carousel of cards: it scrolls sideways and fades at the edge that hides
/// more. The padding leaves room for a card's hover lift, which the viewport would clip.
fn carousel(key: &str, cards: Vec<El>) -> El {
    col()
        .key(format!("carousel-{key}"))
        .w_full()
        .scroll_x()
        .scroll_edge_fade(32.0)
        .child(row().gap(16.0).py(12.0).px(6.0).children(cards))
}

/// A titled row of cards in a horizontal carousel. The title carries the number of titles
/// it holds, so a shelf says how much it shows without counting cards.
pub fn shelf(kit: &Kit, title: &str, cards: Vec<El>) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(shelf_heading(kit, title, Some(cards.len())))
        .child(carousel(title, cards))
}

/// A [`shelf`] whose title carries a "See all" link to a fuller listing, such as Home's
/// per-category rows into Library: same card style throughout, so following it never
/// feels like leaving for a different screen.
pub fn shelf_linked<S: 'static>(
    kit: &Kit,
    title: &str,
    cards: Vec<El>,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .gap(t::SPACE_1)
                .items_center()
                .child(shelf_heading(kit, title, None))
                .child(
                    Button::new("See all")
                        .variant(ButtonVariant::Ghost)
                        .on_press(on_press)
                        .build(kit),
                ),
        )
        .child(carousel(title, cards))
}
