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

/// Width of a landscape tile in [`media_card_wide`]; the picture is 16:9.
pub const WIDE_CARD_W: f32 = 260.0;

/// Width of the panel an open [`media_card_wide`] slides out beside its picture.
pub const PREVIEW_W: f32 = 300.0;

/// What an open [`media_card_wide`] shows beside its picture: a line of facts (year,
/// length, genres) and the synopsis, both empty while they load.
pub struct Preview<'a> {
    pub facts: &'a str,
    pub overview: &'a str,
    /// A silent clip of the title, shown in place of the still once it plays.
    pub clip: Option<&'a rune::Player>,
    /// The Play button's label, translated.
    pub play: &'a str,
}

/// A landscape tile for the streaming Home: the title's `backdrop` still, the title and a
/// caption. It lifts under the pointer and sinks while pressed. Resting on it reports
/// `on_hover(true)` after a short wait (and `false` once the pointer leaves); with a
/// `preview` it widens into a panel of facts, synopsis and a Play button, pushing its
/// neighbours aside on their layout springs, as a streaming app's tiles open.
#[allow(clippy::too_many_arguments)]
pub fn media_card_wide<S: 'static>(
    kit: &Kit,
    title: &str,
    caption: impl Into<String>,
    backdrop: Option<&str>,
    preview: Option<Preview<'_>>,
    on_press: impl Fn(&mut S) + 'static,
    on_play: impl Fn(&mut S) + 'static,
    on_hover: impl Fn(&mut S, bool, &mut rune::Tx) + 'static,
) -> El {
    let initial = title
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let h = WIDE_CARD_W * 9.0 / 16.0;
    let mut picture = el()
        .w(WIDE_CARD_W)
        .h(h)
        .fill(kit.c.layer_02)
        .linear_gradient(2.2, [(0.0, kit.c.layer_03), (1.0, kit.c.layer_01)])
        .items_center()
        .justify_center();
    let clip = preview.as_ref().and_then(|p| p.clip);
    match clip.filter(|clip| clip.state() == rune::PlayerState::Playing) {
        // A playing clip replaces the still and the initial: both would paint over it.
        Some(clip) => picture = picture.video(clip, SurfaceFit::Fill),
        None => {
            picture = picture.child(
                text(initial)
                    .font(TextStyle::new(36.0, 700.0))
                    .color(kit.c.text_faint),
            );
            if let Some(url) = backdrop {
                picture = picture.web_image_fit(url, SurfaceFit::Fill);
            }
            // The player only loads while a surface draws it: a 1 pt one, under the
            // still, until it plays.
            if let Some(clip) = clip {
                picture = picture.child(el().w(1.0).h(1.0).video(clip, SurfaceFit::Fill));
            }
        }
    }
    let mut face = lift(
        row()
            .h(h)
            .radius(kit.radius.md)
            .clip_rounded(kit.radius.md)
            .fill(kit.c.layer_02)
            .child(picture),
    );
    if let Some(preview) = &preview {
        let mut panel = col()
            .w(PREVIEW_W)
            .h_full()
            .gap(4.0)
            .px(t::SPACE_2)
            .py(12.0)
            .child(
                text(title.to_string())
                    .font(kit.ty.body_medium)
                    .color(kit.c.text_base)
                    .truncate(),
            );
        if !preview.facts.is_empty() {
            panel = panel.child(
                text(preview.facts.to_string())
                    .font(kit.ty.text_xsmall)
                    .color(kit.c.text_accent)
                    .truncate(),
            );
        }
        panel = panel
            // Two lines fit between the facts and the button at this height.
            .child(
                text(preview.overview.to_string())
                    .font(kit.ty.text_xsmall)
                    .color(kit.c.text_muted)
                    .wrap()
                    .max_lines(2),
            )
            .child(el().grow(1.0))
            .child(
                row().child(
                    Button::new(preview.play)
                        .variant(ButtonVariant::Submit)
                        .on_press(on_play)
                        .build(kit),
                ),
            );
        face = face.child(panel);
    }
    col()
        .gap(6.0)
        .role("button")
        .label(title.to_string())
        .hover_scale(CARD_HOVER_SCALE)
        .press_scale(0.97)
        .hover_delays(
            std::time::Duration::from_millis(350),
            std::time::Duration::from_millis(150),
        )
        .on_hover_change(move |s: &mut S, over, tx| on_hover(s, over, tx))
        .on_press(on_press)
        .child(face)
        .child(
            text(title.to_string())
                .w(WIDE_CARD_W)
                .font(kit.ty.text_small_medium)
                .color(kit.c.text_base)
                .truncate(),
        )
        .child(
            text(caption.into())
                .w(WIDE_CARD_W)
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_muted)
                .truncate(),
        )
}

/// Width of an [`episode_card`].
pub const EPISODE_W: f32 = 300.0;

/// What an [`episode_card`] shows of one episode. Labels come translated from the caller.
pub struct EpisodeCard<'a> {
    pub number: i64,
    pub title: &'a str,
    /// Air date and length, then where it stands: watched, where to resume, no file yet.
    pub meta: &'a str,
    pub overview: &'a str,
    pub still: Option<&'a str>,
    /// How far in the viewer is, 0 to 1, once started and not finished.
    pub progress: Option<f32>,
    /// Whether a file is here to play; a card without one reads dimmer.
    pub playable: bool,
}

/// An episode as a large card for a series page: its 16:9 still over its number while it
/// loads, a progress bar once started, then number and title, facts, two lines of synopsis
/// and `actions` (such as Details, or Request when there is no file). The still is a
/// `web_image`, which nothing can paint over, so everything else sits under it. Pressing the
/// card calls `on_press`; it lifts under the pointer like the other cards.
pub fn episode_card<S: 'static>(
    kit: &Kit,
    card: EpisodeCard,
    on_press: impl Fn(&mut S) + 'static,
    actions: El,
) -> El {
    let h = EPISODE_W * 9.0 / 16.0;
    let mut still = el()
        .w(EPISODE_W)
        .h(h)
        .radius(kit.radius.md)
        .clip_rounded(kit.radius.md)
        .fill(kit.c.layer_02)
        .items_center()
        .justify_center()
        .child(
            text(card.number.to_string())
                .font(TextStyle::new(36.0, 700.0))
                .color(kit.c.text_faint),
        );
    if let Some(url) = card.still {
        still = still.web_image_fit(url, SurfaceFit::Fill);
    }
    let mut picture = col()
        .w(EPISODE_W)
        .gap(4.0)
        .child(lift(still).radius(kit.radius.md));
    if let Some(done) = card.progress {
        picture = picture.child(
            el().w(EPISODE_W)
                .h(3.0)
                .radius(2.0)
                .fill(kit.c.layer_03)
                .child(
                    el().w(EPISODE_W * done.clamp(0.0, 1.0))
                        .h_full()
                        .radius(2.0)
                        .fill(kit.c.bg_accent),
                ),
        );
    }
    let ink = if card.playable {
        kit.c.text_base
    } else {
        kit.c.text_muted
    };
    let mut body = col().w(EPISODE_W).gap(2.0).child(
        text(format!("{}. {}", card.number, card.title))
            .font(kit.ty.body_medium)
            .color(ink)
            .truncate(),
    );
    if !card.meta.is_empty() {
        body = body.child(
            text(card.meta.to_string())
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_muted)
                .truncate(),
        );
    }
    if !card.overview.is_empty() {
        body = body.child(
            text(card.overview.to_string())
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_faint)
                .wrap()
                .max_lines(2),
        );
    }
    col()
        .w(EPISODE_W)
        .gap(8.0)
        .child(
            col()
                .gap(8.0)
                .role("button")
                .label(card.title.to_string())
                .cursor(rune::Cursor::Pointer)
                .hover_scale(1.03)
                .press_scale(0.98)
                .on_press(on_press)
                .child(picture)
                .child(body),
        )
        .child(actions)
}

/// Height of [`hero_banner`].
pub const HERO_H: f32 = 540.0;

/// What Home's hero shows of one title. Labels come translated from the caller.
pub struct Hero<'a> {
    /// A short tag over the title, such as "Resume" or "New".
    pub badge: &'a str,
    pub title: &'a str,
    /// The title's logo, drawn in place of the title text once it arrives.
    pub logo: Option<&'a Pixels>,
    /// Year and running time, or where to resume.
    pub facts: &'a str,
    pub genres: &'a [String],
    pub overview: &'a str,
    pub backdrop: Option<&'a Pixels>,
    /// A silent clip of the title, shown in place of the backdrop once it plays.
    pub clip: Option<&'a rune::Player>,
    /// Which of `count` rotating titles this is.
    pub at: usize,
    pub count: usize,
    pub play: &'a str,
    /// The glass pill beside Play, glyph included: "ⓘ  More info" on Home, a watched toggle
    /// on a title's own page.
    pub info: &'a str,
}

/// Home's hero: a rounded card inset by `gutter`, the backdrop (or its clip) under a scrim,
/// the logo or title, facts, genre pills, a white Play pill and a glass More info pill, and,
/// when it rotates through titles, arrows and dots. Its text comes in one line after another
/// each time a new title mounts. The backdrop and logo are canvas [`Pixels`]
/// (`ImageCache::url`), not `web_image`: a web image is a DOM layer above the canvas, so
/// nothing could sit on top of it.
pub fn hero_banner<S: 'static>(
    kit: &Kit,
    hero: Hero,
    gutter: f32,
    on_play: impl Fn(&mut S) + 'static,
    on_info: impl Fn(&mut S) + 'static,
    on_step: impl Fn(&mut S, isize) + Clone + 'static,
) -> El {
    let mut stage = col()
        .w_full()
        .h(HERO_H)
        .radius(HERO_RADIUS)
        .clip_rounded(HERO_RADIUS)
        .fill(kit.c.layer_02)
        // Shown until the backdrop arrives, or when there is none.
        .linear_gradient(2.2, [(0.0, kit.c.bg_accent), (1.0, kit.c.layer_02)]);
    match hero
        .clip
        .filter(|clip| clip.state() == rune::PlayerState::Playing)
    {
        Some(clip) => stage = stage.video(clip, SurfaceFit::Fill),
        None => {
            if let Some(pixels) = hero.backdrop {
                stage = stage.pixels_fit(pixels, SurfaceFit::Fill);
            }
            // The player only loads while a surface draws it: a 1 pt one until it plays.
            if let Some(clip) = hero.clip {
                stage = stage.child(
                    el().pin(Some(0.0), Some(0.0), None, None)
                        .w(1.0)
                        .h(1.0)
                        .video(clip, SurfaceFit::Fill),
                );
            }
        }
    }

    let mut lines: Vec<El> = Vec::new();
    if !hero.badge.is_empty() {
        lines.push(
            text(hero.badge.to_string())
                .font(kit.ty.text_xsmall)
                .color(Color::WHITE)
                .px(12.0)
                .py(4.0)
                .radius(999.0)
                .fill(Color::WHITE.alpha(0.14))
                .border(1.0, Color::WHITE.alpha(0.28)),
        );
    }
    lines.push(match hero.logo.filter(|logo| logo.size().0 > 0) {
        // The logo's own shape, at most 420 x 130, against the left edge.
        Some(logo) => {
            let (w, h) = logo.size();
            let scale = (420.0 / w as f32).min(130.0 / h as f32);
            // In white, as streaming heroes draw them: a dark logo would vanish on the scrim.
            el().w(w as f32 * scale)
                .h(h as f32 * scale)
                .pixels_fit(logo, SurfaceFit::Fit)
                .pixels_tint(Color::WHITE)
        }
        None => text(hero.title.to_string())
            .font(TextStyle::new(52.0, 800.0).lh(58.0))
            .color(Color::WHITE)
            .text_shadow(0.0, 2.0, 16.0, Color::BLACK.alpha(0.5))
            .max_lines(2),
    });
    if !hero.facts.is_empty() {
        lines.push(
            text(hero.facts.to_string())
                .font(kit.ty.body_medium)
                .color(Color::WHITE.alpha(0.9)),
        );
    }
    if !hero.overview.is_empty() {
        lines.push(
            text(hero.overview.to_string())
                .font(TextStyle::new(16.0, 400.0).lh(24.0))
                .color(Color::WHITE.alpha(0.85))
                .text_shadow(0.0, 1.0, 8.0, Color::BLACK.alpha(0.6))
                .wrap()
                .max_lines(3),
        );
    }
    if !hero.genres.is_empty() {
        lines.push(
            row()
                .gap(8.0)
                .children(hero.genres.iter().take(4).map(|genre| {
                    text(genre.clone())
                        .font(kit.ty.text_xsmall)
                        .color(Color::WHITE.alpha(0.9))
                        .px(12.0)
                        .py(4.0)
                        .radius(999.0)
                        .border(1.0, Color::WHITE.alpha(0.35))
                })),
        );
    }
    lines.push(
        row()
            .gap(12.0)
            .pt(t::SPACE_1)
            .child(
                pill(
                    &format!("▶  {}", hero.play),
                    Color::WHITE,
                    Color::BLACK,
                    None,
                )
                .on_press(on_play),
            )
            .child(
                pill(
                    hero.info,
                    Color::WHITE.alpha(0.16),
                    Color::WHITE,
                    Some(Color::WHITE.alpha(0.3)),
                )
                .on_press(on_info),
            ),
    );
    // One line after another, rising a little as each fades in.
    let count = lines.len();
    let stagger = rune::Stagger::new(0.07);
    let lines = lines.into_iter().enumerate().map(|(i, line)| {
        line.transition(rune::Transition::offset(0.0, 14.0).combined(rune::Transition::opacity()))
            .enter_delay(stagger.delay(i, count))
    });

    // Keyed so that swapping the still for the playing clip does not remount the text: an unkeyed
    // child is identified by position, and the clip takes the slot the still and its loader had.
    let scrim = col()
        .key("hero-overlay")
        .w_full()
        .grow(1.0)
        .linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [
                (0.0, Color::BLACK.alpha(0.75)),
                (0.5, Color::BLACK.alpha(0.25)),
                (1.0, Color::BLACK.alpha(0.0)),
            ],
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .justify_end()
                .px(t::SPACE_4 * 1.5)
                .pb(t::SPACE_4 * 1.5)
                .linear_gradient(
                    0.0,
                    [
                        (0.0, Color::BLACK.alpha(0.7)),
                        (0.45, Color::BLACK.alpha(0.0)),
                    ],
                )
                .child(col().max_w(560.0).gap(14.0).items_start().children(lines)),
        );
    stage = stage.child(scrim);
    if hero.count > 1 {
        stage = stage.child(
            row()
                .pin(None, None, Some(32.0), Some(36.0))
                .gap(12.0)
                .items_center()
                .child(row().gap(6.0).pr(8.0).children((0..hero.count).map(|i| {
                    let on = i == hero.at;
                    el().w(if on { 22.0 } else { 8.0 })
                        .h(8.0)
                        .radius(4.0)
                        .fill(Color::WHITE.alpha(if on { 0.95 } else { 0.4 }))
                })))
                .child(hero_arrow("‹", "Previous", -1, on_step.clone()))
                .child(hero_arrow("›", "Next", 1, on_step)),
        );
    }
    col()
        .w_full()
        .px(gutter)
        .pt(t::SPACE_2)
        .child(lift(stage).radius(HERO_RADIUS))
}

/// A rounded button with `label`, filled `fill` with `ink` text and an optional border, that
/// grows a little under the pointer. The hero's Play and More info.
fn pill(label: &str, fill: Color, ink: Color, border: Option<Color>) -> El {
    let mut pill = text(label.to_string())
        .font(TextStyle::new(16.0, 650.0).lh(20.0))
        .color(ink)
        .px(26.0)
        .py(12.0)
        .radius(999.0)
        .fill(fill)
        .role("button")
        .cursor(rune::Cursor::Pointer)
        .hover_scale(1.05)
        .press_scale(0.97);
    if let Some(border) = border {
        pill = pill.border(1.0, border);
    }
    pill
}

/// A round glass arrow that moves the hero `way` titles along.
fn hero_arrow<S: 'static>(
    glyph: &str,
    label: &str,
    way: isize,
    on_step: impl Fn(&mut S, isize) + 'static,
) -> El {
    el().w(44.0)
        .h(44.0)
        .radius(22.0)
        .items_center()
        .justify_center()
        .fill(Color::WHITE.alpha(0.12))
        .border(1.0, Color::WHITE.alpha(0.3))
        .role("button")
        .label(label)
        .cursor(rune::Cursor::Pointer)
        .hover_scale(1.1)
        .press_scale(0.94)
        .on_press(move |s: &mut S| on_step(s, way))
        .child(
            text(glyph.to_string())
                .font(TextStyle::new(26.0, 400.0).lh(26.0))
                .color(Color::WHITE),
        )
}

/// The page behind Home: `picture` (the hero's) shrunk to a few pixels and stretched, so it
/// reads as a heavy blur of the hero, darkened and fading into the page colour further down.
/// Pin it as a page's first child so everything else draws over it. `key` names the picture
/// (its URL or title), so it is shrunk once.
pub fn ambient(kit: &Kit, picture: Option<&Pixels>, key: &str) -> El {
    // It reaches up past the page's top padding, so a bar floating there sits on the wash too.
    let wash = el()
        .pin(Some(0.0), Some(-AMBIENT_REACH), Some(0.0), None)
        .w_full()
        .h(AMBIENT_H + AMBIENT_REACH);
    // One opaque picture with the fade to the page baked in. A fill, the picture and a gradient
    // on top cost three passes over the top of the screen on every frame a clip plays; until
    // the picture arrives, the page's own colour shows and nothing is drawn.
    match picture.and_then(|picture| wash_of(picture, key, kit.c.bg_base)) {
        Some(wash_pixels) => wash.pixels_fit(&wash_pixels, SurfaceFit::Fill),
        None => wash,
    }
}

/// Columns and rows of [`ambient`]'s picture; the GPU's smoothing between rows makes the fade.
/// Keep it 16 x 9: a 16 x 18 picture drew only the left three quarters of the page in WebGL2.
const WASH_SIZE: (u32, u32) = (16, 9);

/// `picture` averaged down to [`WASH_SIZE`] and faded into `page` ([`fade_to`]) once it has
/// arrived, kept under `key` for the last picture asked: the wash is the hero's, and one hero
/// shows at a time.
fn wash_of(picture: &Pixels, key: &str, page: Color) -> Option<Pixels> {
    thread_local! {
        static HELD: std::cell::RefCell<Option<(String, Pixels)>> = const { std::cell::RefCell::new(None) };
    }
    // The page colour is part of the key: a theme change bakes the fade again.
    let source = format!("{key} {}", page.hex());
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        if held.as_ref().is_none_or(|(url, _)| *url != source) {
            let (w, h, rgba) = picture.to_rgba()?;
            let (nw, nh) = WASH_SIZE;
            let small = shrink(w, h, &rgba, nw, nh)?;
            *held = Some((
                source,
                Pixels::from_rgba(nw, nh, fade_to(&small, nw, nh, page)),
            ));
        }
        held.as_ref().map(|(_, small)| small.clone())
    })
}

/// RGBA `rgba` (`w` x `h`) blended row by row into the opaque `page` colour: 45% of it at the
/// top, 70% just above the middle, all of it on the bottom row, so the wash ends in the page.
fn fade_to(rgba: &[u8], w: u32, h: u32, page: Color) -> Vec<u8> {
    let encode = |linear: f32| {
        let v = if linear <= 0.003_130_8 {
            linear * 12.92
        } else {
            1.055 * linear.powf(1.0 / 2.4) - 0.055
        };
        v.clamp(0.0, 1.0) * 255.0
    };
    let ink = [encode(page.r), encode(page.g), encode(page.b)];
    let mut out = Vec::with_capacity(rgba.len());
    for (y, row) in rgba.chunks_exact(w as usize * 4).enumerate() {
        // 0 on the bottom row, 1 on the top one.
        let up = 1.0 - y as f32 / (h.max(2) - 1) as f32;
        let cover = if up < 0.55 {
            1.0 - 0.3 * up / 0.55
        } else {
            0.7 - 0.25 * (up - 0.55) / 0.45
        };
        for px in row.as_chunks::<4>().0 {
            for (value, ink) in px[..3].iter().zip(ink) {
                out.push((f32::from(*value) * (1.0 - cover) + ink * cover).round() as u8);
            }
            out.push(u8::MAX);
        }
    }
    out
}

/// RGBA `rgba` (`w` x `h`) averaged down to `nw` x `nh`, each output pixel the mean of the
/// block it covers. `None` for an empty or short picture.
fn shrink(w: u32, h: u32, rgba: &[u8], nw: u32, nh: u32) -> Option<Vec<u8>> {
    let (w, h, nw, nh) = (w as usize, h as usize, nw as usize, nh as usize);
    if w < nw || h < nh || rgba.len() < w * h * 4 {
        return None;
    }
    let mut out = Vec::with_capacity(nw * nh * 4);
    for oy in 0..nh {
        for ox in 0..nw {
            let (x0, x1) = (ox * w / nw, (ox + 1) * w / nw);
            let (y0, y1) = (oy * h / nh, (oy + 1) * h / nh);
            let mut sum = [0u64; 4];
            for y in y0..y1 {
                for px in rgba[(y * w + x0) * 4..(y * w + x1) * 4].chunks_exact(4) {
                    for (total, value) in sum.iter_mut().zip(px) {
                        *total += u64::from(*value);
                    }
                }
            }
            let n = ((x1 - x0) * (y1 - y0)) as u64;
            out.extend(sum.map(|total| (total / n) as u8));
        }
    }
    Some(out)
}

/// How far down the page the ambient wash reaches: past the hero into the first rows.
const AMBIENT_H: f32 = 1100.0;
/// How far [`ambient`] reaches above the top of the element it is pinned in.
const AMBIENT_REACH: f32 = 96.0;
const HERO_RADIUS: f32 = 24.0;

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

thread_local! {
    /// Each carousel's last known `(offset, max, viewport)` width, by key: what its arrows
    /// read to page it and to hide at an end. Kept out of `State`, like the hero's backdrop.
    static SCROLLED: std::cell::RefCell<std::collections::HashMap<String, [f32; 3]>> =
        Default::default();
}

/// One horizontal carousel of cards: it scrolls sideways and fades at the edge that hides
/// more. On a full-bleed page (`gutter` > 0) the page margins hold arrows that page it,
/// shown while the pointer is on the row; the padding leaves room for a card's hover lift.
pub fn carousel<S: 'static>(key: &str, gutter: f32, cards: Vec<El>) -> El {
    let key = format!("carousel-{key}");
    let watched = key.clone();
    let scroller = col()
        .key(key.clone())
        .h_fit()
        .scroll_x()
        .scroll_edge_fade(32.0)
        .on_scroll_offset(move |at| {
            SCROLLED.with(|m| {
                m.borrow_mut()
                    .insert(watched.clone(), [at.offset[0], at.max[0], at.viewport[0]])
            });
        })
        .child(row().gap(12.0).py(12.0).px(6.0).children(cards));
    // A padded page has no margin to hold arrows; the edge fade says there is more.
    if gutter <= 0.0 {
        return scroller.w_full();
    }
    let [offset, max, _] =
        SCROLLED
            .with(|m| m.borrow().get(&key).copied())
            .unwrap_or([0.0, f32::MAX, 0.0]);
    row()
        .w_full()
        .hover_group()
        .child(carousel_arrow::<S>(&key, gutter, -1.0, offset > 1.0))
        .child(scroller.grow(1.0).min_w(0.0))
        .child(carousel_arrow::<S>(&key, gutter, 1.0, offset < max - 1.0))
}

/// One side's arrow in a carousel's page margin: shown while the pointer is on the row and
/// there is more that way, and pages the row by most of its width when pressed.
// ponytail: whether there is more is read at build time, so an arrow can linger a frame
// after a wheel reaches the end; a live opacity bound to the offset would fix that.
fn carousel_arrow<S: 'static>(key: &str, w: f32, way: f32, more: bool) -> El {
    let strip = el().w(w).h_full().items_center().justify_center();
    if !more {
        return strip;
    }
    let key = key.to_string();
    strip
        .role("button")
        .label(if way < 0.0 { "Previous" } else { "Next" })
        .cursor(rune::Cursor::Pointer)
        .group_opacity(0.0, 1.0)
        .hover_scale(1.2)
        .on_press(move |_: &mut S, tx: &mut rune::Tx| {
            let target = SCROLLED.with(|m| {
                let mut m = m.borrow_mut();
                let at = m.get_mut(&key)?;
                at[0] = (at[0] + way * at[2] * 0.85).clamp(0.0, at[1]);
                Some(at[0])
            });
            if let Some(x) = target {
                tx.scroll_to(key.clone(), x, 0.0);
            }
        })
        .child(
            text(if way < 0.0 { "‹" } else { "›" })
                .font(TextStyle::new(44.0, 300.0))
                .color(Color::WHITE),
        )
}

/// A titled row of cards in a horizontal carousel. The title carries the number of titles
/// it holds, so a shelf says how much it shows without counting cards. `gutter` is the side
/// margin of a full-bleed page (`tokens::PAGE_GUTTER`), or 0 inside a padded one.
pub fn shelf<S: 'static>(kit: &Kit, title: &str, gutter: f32, cards: Vec<El>) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(shelf_heading(kit, title, Some(cards.len())).px(gutter))
        .child(carousel::<S>(title, gutter, cards))
}

/// A [`shelf`] whose title carries a "See all" link to a fuller listing, such as Home's
/// per-category rows into Library: same card style throughout, so following it never
/// feels like leaving for a different screen.
pub fn shelf_linked<S: 'static>(
    kit: &Kit,
    title: &str,
    see_all: &str,
    gutter: f32,
    cards: Vec<El>,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .gap(t::SPACE_1)
                .px(gutter)
                .items_center()
                .child(shelf_heading(kit, title, None))
                .child(
                    Button::new(see_all)
                        .variant(ButtonVariant::Ghost)
                        .on_press(on_press)
                        .build(kit),
                ),
        )
        .child(carousel::<S>(title, gutter, cards))
}

#[cfg(test)]
mod wash_tests {
    use super::{fade_to, shrink};
    use rune::Color;

    #[test]
    fn shrink_averages_each_block() {
        // 2 x 1: black then white, down to one grey pixel.
        let rgba = [0, 0, 0, 255, 255, 255, 255, 255];
        assert_eq!(shrink(2, 1, &rgba, 1, 1), Some(vec![127, 127, 127, 255]));
        assert_eq!(shrink(1, 1, &rgba[..4], 2, 1), None);
    }

    #[test]
    fn the_wash_ends_in_the_page_colour() {
        // One white column, three rows, over a black page.
        let white = [255u8; 12];
        let faded = fade_to(&white, 1, 3, Color::BLACK);
        // Top: 45% page; bottom: all page, so the wash meets the page without a seam.
        assert_eq!(&faded[..4], &[140, 140, 140, 255]);
        assert_eq!(&faded[8..], &[0, 0, 0, 255]);
    }
}
