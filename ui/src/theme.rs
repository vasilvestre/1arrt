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
    ("Default", "", "", ""),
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
    let (name, bg, fg, accent) = SCHEMES
        .iter()
        .find(|(name, ..)| *name == theme)
        .copied()
        .unwrap_or(SCHEMES[0]);
    if name == "Default" {
        return Kit::neutral(dark);
    }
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
    Kit::from_palette_focus(seed, PaletteFocus::Accent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hex_in_schemes_parses() {
        for (name, bg, fg, accent) in SCHEMES {
            if name == "Default" {
                continue;
            }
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
    fn default_theme_light_is_the_neutral_light_kit() {
        let light = kit(DEFAULT_THEME, false);
        assert_eq!(light.c.bg_base, Kit::neutral(false).c.bg_base);
    }
}
