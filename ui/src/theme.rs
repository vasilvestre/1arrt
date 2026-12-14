//! Theme helpers for onerarrt UI.

use rune::Color;
use rune::color::hex;
use rune_kit::{Kit, PaletteFocus, PaletteSeed, PopupBackdrop};

/// OKLab lightness [`retone`] targets for a scheme's light counterpart: a crisp near-white
/// page, dark ink, and an accent darkened enough to stay legible on it. A dark theme's own
/// `fg`/`bg`/accent are tuned for the opposite role (soft off-white ink on near-black, a
/// bright accent on a dark page), so reusing them as-is for light reads muddy and low
/// contrast, which is what made the first light mode look "a bit dark".
const LIGHT_BG_L: f32 = 0.97;
const LIGHT_FG_L: f32 = 0.22;
const LIGHT_ACCENT_L: f32 = 0.45;

/// `c` with its OKLab lightness replaced by `l`, keeping its hue and chroma.
fn retone(c: Color, l: f32) -> Color {
    let [_, a, b, alpha] = c.to_oklab();
    Color::from_oklab([l, a, b, alpha])
}

/// Spacing and size tokens for the shell and shared components.
pub mod tokens {
    /// 8 point gap or inset.
    pub const SPACE_1: f32 = 8.0;
    /// 16 point gap or inset.
    pub const SPACE_2: f32 = 16.0;
    /// 24 point gap or inset.
    pub const SPACE_3: f32 = 24.0;
    /// 32 point gap or inset.
    pub const SPACE_4: f32 = 32.0;

    /// Fixed sidebar width.
    pub const SIDEBAR_W: f32 = 240.0;
    /// Widest the page content grows on large windows.
    pub const CONTENT_MAX_W: f32 = 1100.0;
    /// Side margin of a full-bleed page (the streaming Home), where rows and the hero's
    /// text start while the pictures run to the window's edges.
    pub const PAGE_GUTTER: f32 = 48.0;

    /// Small radius for chips and inputs inside cards.
    pub const RADIUS_SM: f32 = 4.0;
    /// Default control radius.
    pub const RADIUS_MD: f32 = 6.0;
    /// Card and panel radius.
    pub const RADIUS_LG: f32 = 8.0;
}

/// Known color schemes a user can pick in Settings > General: name, background,
/// foreground and accent as hex. Every scheme derives its kit with
/// [`Kit::from_palette_focus`], including `Default`, which is this app's own navy palette.
const SCHEMES: [(&str, &str, &str, &str); 9] = [
    ("Default", "#0B0F1B", "#E6E8F5", "#7C5CFF"),
    ("Glass", "#080B14", "#E9EBF8", "#7C5CFF"),
    ("Darcula", "#2B2B2B", "#A9B7C6", "#CC7832"),
    ("Dracula", "#282A36", "#F8F8F2", "#BD93F9"),
    ("Nord", "#2E3440", "#D8DEE9", "#88C0D0"),
    ("Monokai", "#272822", "#F8F8F2", "#F92672"),
    ("Solarized Dark", "#002B36", "#839496", "#268BD2"),
    ("One Dark", "#282C34", "#ABB2BF", "#61AFEF"),
    ("Gruvbox Dark", "#282828", "#EBDBB2", "#FE8019"),
];

/// Theme names, in [`SCHEMES`] order.
pub const THEMES: [&str; 9] = [
    "Default",
    "Glass",
    "Darcula",
    "Dracula",
    "Nord",
    "Monokai",
    "Solarized Dark",
    "One Dark",
    "Gruvbox Dark",
];

/// The theme used when no theme is stored, or a stored name is no longer valid.
pub const DEFAULT_THEME: &str = "Default";

/// The translucent scheme: surfaces over a picture frost it instead of covering it (see
/// [`blur`] and [`tint`]).
pub const GLASS_THEME: &str = "Glass";

/// Backdrop blur standard deviation, in points, for [`GLASS_THEME`] surfaces.
const GLASS_BLUR: f32 = 18.0;

/// Opacity of a [`GLASS_THEME`] tint over the blur, low enough for the picture to read through.
const GLASS_TINT_ALPHA: f32 = 0.62;

/// Home layout names a user can pick in Settings > General. `Classic` is the existing
/// shelves-only Home; `Streaming` adds a hero banner above them (see
/// `components::hero_banner` and `screens::library_views::home`).
pub const LAYOUTS: [&str; 2] = ["Classic", "Streaming"];

/// The layout used when no layout is stored, or a stored name is no longer valid.
pub const DEFAULT_LAYOUT: &str = "Classic";

/// UI mode names a user can pick in Settings > General. `full` shows both Watch and
/// Manage with a toggle; `admin` hides Watch, for a server whose viewers play through a
/// real Jellyfin client instead of this one.
pub const MODES: [&str; 2] = ["full", "admin"];

/// The mode used when no mode is stored, or a stored name is no longer valid.
pub const DEFAULT_MODE: &str = "full";

/// Resolve the kit for `theme` (a name from [`THEMES`], falling back to
/// [`DEFAULT_THEME`] when unknown) in `dark` or light appearance.
///
/// `Default` is this app's navy page with a violet accent. A named scheme is authored
/// dark; its light counterpart keeps each color's hue but [`retone`]s it toward a light
/// page, dark ink and a legible accent, rather than reusing the dark seed's colors as-is
/// (see [`LIGHT_BG_L`] and friends).
pub fn kit(theme: &str, dark: bool) -> Kit {
    let (_name, bg, fg, accent) = SCHEMES
        .iter()
        .find(|(name, ..)| *name == theme)
        .copied()
        .unwrap_or(SCHEMES[0]);
    let bg = hex(bg).unwrap_or(Color::BLACK);
    let fg = hex(fg).unwrap_or(Color::WHITE);
    let accent = hex(accent).unwrap_or(Color::WHITE);
    let seed = if dark {
        PaletteSeed { bg, fg, accent }
    } else {
        PaletteSeed {
            bg: retone(fg, LIGHT_BG_L),
            fg: retone(bg, LIGHT_FG_L),
            accent: retone(accent, LIGHT_ACCENT_L),
        }
    };
    let mut kit = Kit::from_palette_focus(seed, PaletteFocus::Accent);
    // Primary buttons, selected filter chips and the selected tab paint `bg_contrast` and
    // `bg_icon_button_contrast`, which the palette sets to the ink colour. On a dark page that
    // makes them the brightest pixels on the screen, so they take a darkened accent instead.
    // `bg_accent` itself is also a fill (accent badges, switch and radio tracks) and is paired
    // with `text_contrast`, so it moves to the same darkened accent and keeps white ink legible.
    let vivid = kit.c.bg_accent;
    let solid = solid_accent(vivid);
    kit.c.bg_accent = solid;
    kit.c.bg_contrast = solid;
    kit.c.bg_icon_button_contrast = solid;
    kit.c.text_contrast = Color::WHITE;
    kit.c.icon_contrast = Color::WHITE;
    kit.c.submit_fg = Color::WHITE;
    kit.c.submit_icon = Color::WHITE;
    // Selected sidebar rows and pressed controls paint `c.pressed`; tint it with the bright
    // accent so "selected" stays vivid against the darkened fills.
    kit.c.pressed = rune_kit::over(with_alpha(vivid, 0.22), kit.c.layer_01);
    // Menu, Select, Popover, Combobox and HoverCard take their backdrop from this one metric,
    // so the translucent scheme frosts the whole overlay layer without touching a component.
    if theme == GLASS_THEME {
        kit.metrics.popup_backdrop = Some(PopupBackdrop::frosted(GLASS_BLUR, 0.6));
        // Translucent tokens are solved over the page, so they look as they would in sRGB.
        kit.blend_over = Some(kit.c.bg_base);
    }
    kit
}

/// `accent` darkened until white ink on it clears 4.5:1 with room for the 20 % sheen the kit
/// paints on top of filled buttons, whatever hue a scheme picks.
fn solid_accent(accent: Color) -> Color {
    let [mut l, a, b, alpha] = accent.to_oklab();
    while l > 0.0 && Color::from_oklab([l, a, b, alpha]).luminance() > 0.12 {
        l -= 0.02;
    }
    Color::from_oklab([l, a, b, alpha])
}

/// `c` at a new opacity, keeping its colour.
fn with_alpha(c: Color, alpha: f32) -> Color {
    let [l, a, b, _] = c.to_oklab();
    Color::from_oklab([l, a, b, alpha])
}

/// Backdrop blur sigma in points for a surface over a picture: non-zero only for
/// [`GLASS_THEME`], which records it in `Kit::metrics`. Pass it to `El::backdrop_blur`, on its
/// own it draws nothing.
pub fn blur(kit: &Kit) -> f32 {
    kit.metrics.popup_backdrop.map_or(0.0, |b| b.sigma)
}

/// `fill` as a translucent tint over [`blur`] for [`GLASS_THEME`], else `fill` unchanged, so
/// an opaque theme keeps its flat scrim.
pub fn tint(kit: &Kit, fill: Color) -> Color {
    if blur(kit) == 0.0 {
        fill
    } else {
        with_alpha(fill, GLASS_TINT_ALPHA)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hex_in_schemes_parses() {
        for (name, bg, fg, accent) in SCHEMES {
            assert!(hex(bg).is_some(), "{name} bg {bg}");
            assert!(hex(fg).is_some(), "{name} fg {fg}");
            assert!(hex(accent).is_some(), "{name} accent {accent}");
        }
    }

    #[test]
    fn unknown_theme_falls_back_to_default() {
        let default = kit(DEFAULT_THEME, true);
        let unknown = kit("not-a-real-theme", true);
        assert_eq!(default.c.bg_base, unknown.c.bg_base);
    }

    #[test]
    fn named_schemes_pick_up_their_accent() {
        let kit = kit("Dracula", true);
        // The accent text and icons keep the scheme's own hue; accent *fills* are darkened
        // so white ink stays readable on them.
        assert_eq!(kit.c.text_accent, hex("#BD93F9").unwrap());
        assert!(kit.c.bg_accent.luminance() < kit.c.text_accent.luminance());
    }

    #[test]
    fn light_is_a_crisp_light_page_with_dark_ink() {
        let dark = kit("Nord", true);
        let light = kit("Nord", false);
        assert!(dark.c.bg_base.luminance() < light.c.bg_base.luminance());
        // A real light page, not just lighter than the dark one: close to white, with ink
        // dark enough to read easily (the original complaint: swapping the dark theme's
        // own soft off-white ink in as the page color read as "a bit dark").
        assert!(
            light.c.bg_base.luminance() > 0.80,
            "{}",
            light.c.bg_base.luminance()
        );
        assert!(
            light.c.text_base.luminance() < 0.10,
            "{}",
            light.c.text_base.luminance()
        );
    }

    #[test]
    fn default_theme_is_the_seeded_app_palette() {
        let dark = kit(DEFAULT_THEME, true);
        // A navy page, not the neutral shortcut's flat gray.
        assert!(dark.c.bg_base.luminance() < 0.10);
        assert!(dark.c.bg_base.b > dark.c.bg_base.r, "page leans blue");
        assert_eq!(dark.c.text_accent, hex("#7C5CFF").unwrap());
        assert!(
            dark.c.bg_accent.luminance() < dark.c.text_accent.luminance(),
            "accent fills are darkened for white ink"
        );
        // Derived elevation: the layers must step away from the page.
        assert_ne!(dark.c.layer_01, dark.c.bg_base);
        let light = kit(DEFAULT_THEME, false);
        assert!(light.c.bg_base.luminance() > 0.80);
        assert!(light.c.text_base.luminance() < 0.10);
    }

    #[test]
    fn only_the_glass_scheme_frosts_surfaces() {
        let glass = kit(GLASS_THEME, true);
        assert!(blur(&glass) > 0.0);
        assert_eq!(glass.metrics.popup_backdrop.unwrap().fill_alpha, 0.6);
        assert!(glass.blend_over.is_some());
        for name in THEMES.into_iter().filter(|name| *name != GLASS_THEME) {
            let plain = kit(name, true);
            assert_eq!(blur(&plain), 0.0, "{name}");
            assert!(plain.metrics.popup_backdrop.is_none(), "{name}");
            // An opaque scheme keeps its scrim exactly as authored.
            assert_eq!(
                tint(&plain, Color::BLACK.alpha(0.6)),
                Color::BLACK.alpha(0.6)
            );
        }
        assert_eq!(tint(&glass, Color::BLACK).a, GLASS_TINT_ALPHA);
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (a.luminance(), b.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Accent-filled controls carry white ink, and `bg_accent` is a fill too (accent badges,
    /// switch and radio tracks), so every scheme must keep white readable on both in both
    /// modes, and the fill must stay visible against its own page.
    #[test]
    fn accent_filled_controls_keep_white_ink_legible() {
        for (name, ..) in SCHEMES {
            for dark in [true, false] {
                let k = kit(name, dark);
                for (what, fill) in [
                    ("bg_contrast", k.c.bg_contrast),
                    ("bg_icon_button_contrast", k.c.bg_icon_button_contrast),
                    ("bg_accent", k.c.bg_accent),
                ] {
                    let on_white = contrast(fill, Color::WHITE);
                    assert!(
                        on_white >= 4.5,
                        "{name} dark={dark} {what}: {on_white:.2}:1"
                    );
                    let lum = fill.luminance();
                    assert!(
                        lum <= 0.13,
                        "{name} dark={dark} {what}: luminance {lum:.3} is too light for white ink"
                    );
                }
            }
        }
    }
}
