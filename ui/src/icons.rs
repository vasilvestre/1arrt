//! Player icons rune-kit does not ship, drawn on a 24 point grid in the element's colour.

use rune::Icon;

/// Attributes of a 2 point round outline, spliced into icon bodies with `concat!`.
macro_rules! stroke {
    () => {
        r#"fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round""#
    };
}

macro_rules! icon {
    ($name:ident, $id:literal, $body:expr) => {
        pub static $name: Icon = Icon {
            name: $id,
            view: 24.0,
            body: $body,
        };
    };
}

icon!(
    PLAY,
    "onerarrt-play",
    r#"<path d="M7 4.5V19.5L19.5 12Z" fill="currentColor"/>"#
);
icon!(
    PAUSE,
    "onerarrt-pause",
    r#"<rect x="6" y="4.5" width="4" height="15" rx="1" fill="currentColor"/><rect x="14" y="4.5" width="4" height="15" rx="1" fill="currentColor"/>"#
);
icon!(
    BACK,
    "onerarrt-back",
    concat!(r#"<path d="M15 5L8 12L15 19" "#, stroke!(), "/>")
);
icon!(
    PREVIOUS,
    "onerarrt-previous",
    r#"<rect x="5" y="5" width="2.5" height="14" rx="1" fill="currentColor"/><path d="M19 5.5V18.5L9 12Z" fill="currentColor"/>"#
);
icon!(
    NEXT,
    "onerarrt-next",
    r#"<path d="M5 5.5V18.5L15 12Z" fill="currentColor"/><rect x="16.5" y="5" width="2.5" height="14" rx="1" fill="currentColor"/>"#
);
icon!(
    VOLUME,
    "onerarrt-volume",
    concat!(
        r#"<path d="M3.5 9.5H7L11.5 5.5V18.5L7 14.5H3.5Z" fill="currentColor"/><path d="M15 9A4 4 0 0 1 15 15M17.5 6.5A7.5 7.5 0 0 1 17.5 17.5" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    MUTED,
    "onerarrt-muted",
    concat!(
        r#"<path d="M3.5 9.5H7L11.5 5.5V18.5L7 14.5H3.5Z" fill="currentColor"/><path d="M15.5 9.5L20.5 14.5M20.5 9.5L15.5 14.5" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    GEAR,
    "onerarrt-gear",
    concat!(
        r#"<path d="M22.31 10L22.31 14L19.23 14.35L18.77 15.45L20.7 17.87L17.87 20.7L15.45 18.77L14.35 19.23L14 22.31L10 22.31L9.65 19.23L8.55 18.77L6.13 20.7L3.3 17.87L5.23 15.45L4.77 14.35L1.69 14L1.69 10L4.77 9.65L5.23 8.55L3.3 6.13L6.13 3.3L8.55 5.23L9.65 4.77L10 1.69L14 1.69L14.35 4.77L15.45 5.23L17.87 3.3L20.7 6.13L18.77 8.55L19.23 9.65Z" "#,
        r#"fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/><circle cx="12" cy="12" r="3" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    MENU,
    "onerarrt-menu",
    concat!(r#"<path d="M4 6.5H20M4 12H20M4 17.5H20" "#, stroke!(), "/>")
);
icon!(
    FULLSCREEN,
    "onerarrt-fullscreen",
    concat!(
        r#"<path d="M4 9V4H9M15 4H20V9M20 15V20H15M9 20H4V15" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    EXIT_FULLSCREEN,
    "onerarrt-exit-fullscreen",
    concat!(
        r#"<path d="M9 4V9H4M20 9H15V4M15 20V15H20M4 15H9V20" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    PIP,
    "onerarrt-pip",
    concat!(
        r#"<rect x="2.5" y="4.5" width="19" height="15" rx="2" "#,
        stroke!(),
        r#"/><rect x="12" y="11.5" width="7" height="5.5" rx="1" fill="currentColor"/>"#
    )
);
