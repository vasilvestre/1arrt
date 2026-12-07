//! Theme helpers for onerarrt UI.

use rune::Color;
use rune::color::hex;
use rune_kit::{Kit, PaletteFocus, PaletteSeed};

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

    /// Small radius for chips and inputs inside cards.
    pub const RADIUS_SM: f32 = 4.0;
    /// Default control radius.
    pub const RADIUS_MD: f32 = 6.0;
    /// Card and panel radius.
    pub const RADIUS_LG: f32 = 8.0;
}

/// Known color schemes a user can pick in Settings > General: name, background,
/// foreground and accent as hex. `Default` keeps `rune-kit`'s own tuned neutral dark
/// kit instead of deriving one from three colors; the rest are well-known editor dark
/// themes, built with [`Kit::from_palette_focus`].
const SCHEMES: [(&str, &str, &str, &str); 8] = [
    ("Default", "#0B0F1B", "#E6E8F5", "#7C5CFF"),
    ("Darcula", "#2B2B2B", "#A9B7C6", "#CC7832"),
    ("Dracula", "#282A36", "#F8F8F2", "#BD93F9"),
    ("Nord", "#2E3440", "#D8DEE9", "#88C0D0"),
    ("Monokai", "#272822", "#F8F8F2", "#F92672"),
    ("Solarized Dark", "#002B36", "#839496", "#268BD2"),
    ("One Dark", "#282C34", "#ABB2BF", "#61AFEF"),
    ("Gruvbox Dark", "#282828", "#EBDBB2", "#FE8019"),
];

/// Theme names, in [`SCHEMES`] order.
pub const THEMES: [&str; 8] = [
    "Default",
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
/// `Default` is `rune-kit`'s own tuned neutral kit for either appearance. A named
/// scheme is authored dark; its light counterpart keeps each color's hue but
/// [`retone`]s it toward a light page, dark ink and a legible accent, rather than
/// reusing the dark seed's colors as-is (see [`LIGHT_BG_L`] and friends).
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
    // Selected sidebar rows and pressed controls paint `c.pressed`; tint it with the accent
    // so "selected" reads as the app's colour instead of one more gray.
    kit.c.pressed = rune_kit::over(with_alpha(kit.c.bg_accent, 0.22), kit.c.layer_01);
    // Primary buttons, selected filter chips and the selected tab paint `bg_contrast` and
    // `bg_icon_button_contrast`, which the palette sets to the ink colour. On a dark page that
    // makes them the brightest pixels on the screen; paint them with the accent instead.
    let solid = solid_accent(kit.c.bg_accent);
    kit.c.bg_contrast = solid;
    kit.c.bg_icon_button_contrast = solid;
    kit.c.text_contrast = Color::WHITE;
    kit.c.icon_contrast = Color::WHITE;
    kit.c.submit_fg = Color::WHITE;
    kit
}

/// `accent` darkened until white ink on it clears 4.5:1, so accent-filled buttons stay legible
/// whatever hue a scheme picks.
fn solid_accent(accent: Color) -> Color {
    let [mut l, a, b, alpha] = accent.to_oklab();
    while l > 0.0 && Color::from_oklab([l, a, b, alpha]).luminance() > 0.18 {
        l -= 0.02;
    }
    Color::from_oklab([l, a, b, alpha])
}

/// `c` at a new opacity, keeping its colour.
fn with_alpha(c: Color, alpha: f32) -> Color {
    let [l, a, b, _] = c.to_oklab();
    Color::from_oklab([l, a, b, alpha])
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
        assert_eq!(kit.c.bg_accent, hex("#BD93F9").unwrap());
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
        assert_eq!(dark.c.bg_accent, hex("#7C5CFF").unwrap());
        // Derived elevation: the layers must step away from the page.
        assert_ne!(dark.c.layer_01, dark.c.bg_base);
        let light = kit(DEFAULT_THEME, false);
        assert!(light.c.bg_base.luminance() > 0.80);
        assert!(light.c.text_base.luminance() < 0.10);
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (a.luminance(), b.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Accent-filled actions carry white ink, so every scheme must stay readable on them in
    /// both modes. This is the guardrail for recolouring `bg_contrast` away from the ink.
    #[test]
    fn accent_filled_actions_keep_white_ink_legible() {
        for (name, ..) in SCHEMES {
            for dark in [true, false] {
                let k = kit(name, dark);
                for (fill, ink) in [
                    (k.c.bg_contrast, k.c.text_contrast),
                    (k.c.bg_icon_button_contrast, k.c.submit_fg),
                ] {
                    let ratio = contrast(fill, ink);
                    assert!(ratio >= 4.5, "{name} dark={dark}: {ratio:.2}:1");
                }
            }
        }
    }
}
