//! Theme helpers for onerarrt UI.

use rune_kit::Kit;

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

/// Resolve the kit for the UI.
///
/// The shell is dark only, so the argument is a hint and the neutral dark kit is always used.
pub fn kit(_dark: bool) -> Kit {
    Kit::neutral(true)
}

/// The UI is dark only.
pub fn is_dark() -> bool {
    true
}
