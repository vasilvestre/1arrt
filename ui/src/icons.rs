//! Player and navigation icons rune-kit does not ship, drawn on a 24 point grid in the
//! element's colour.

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
icon!(
    HOME,
    "onerarrt-home",
    concat!(
        r#"<path d="M4 10.5L12 4L20 10.5V19.5H14.5V14H9.5V19.5H4Z" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    FILM,
    "onerarrt-film",
    concat!(
        r#"<rect x="3.5" y="5" width="17" height="14" rx="2.5" "#,
        stroke!(),
        r#"/><path d="M8 5V19M16 5V19" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    SERIES,
    "onerarrt-series",
    concat!(
        r#"<rect x="3.5" y="6" width="17" height="11" rx="2" "#,
        stroke!(),
        r#"/><path d="M9 20.5H15" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    SPARKLE,
    "onerarrt-sparkle",
    r#"<path d="M12 3.5L14 10L20.5 12L14 14L12 20.5L10 14L3.5 12L10 10Z" fill="currentColor"/>"#
);
icon!(
    COMPASS,
    "onerarrt-compass",
    concat!(
        r#"<circle cx="12" cy="12" r="8.5" "#,
        stroke!(),
        r#"/><path d="M15.5 8.5L13.5 13.5L8.5 15.5L10.5 10.5Z" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    INBOX,
    "onerarrt-inbox",
    concat!(
        r#"<path d="M3.5 13.5L6 5.5H18L20.5 13.5V18.5H3.5Z" "#,
        stroke!(),
        r#"/><path d="M3.5 13.5H9L10.5 15.5H13.5L15 13.5H20.5" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    SEARCH,
    "onerarrt-search",
    concat!(
        r#"<circle cx="10.5" cy="10.5" r="6.5" "#,
        stroke!(),
        r#"/><path d="M15.5 15.5L20 20" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    MAGNET,
    "onerarrt-magnet",
    concat!(
        r#"<path d="M5.5 4V12A6.5 6.5 0 0 0 18.5 12V4H14V12A2 2 0 0 1 10 12V4Z" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    CALENDAR,
    "onerarrt-calendar",
    concat!(
        r#"<rect x="3.5" y="5.5" width="17" height="15" rx="2.5" "#,
        stroke!(),
        r#"/><path d="M3.5 10.5H20.5M8 3.5V7.5M16 3.5V7.5" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    DOWNLOAD,
    "onerarrt-download",
    concat!(
        r#"<path d="M12 4V15M7.5 10.5L12 15L16.5 10.5M4.5 19.5H19.5" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    STACK,
    "onerarrt-stack",
    concat!(
        r#"<path d="M12 3.5L21 8L12 12.5L3 8Z" "#,
        stroke!(),
        r#"/><path d="M3 12.5L12 17L21 12.5M3 16.5L12 21L21 16.5" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    BUILDING,
    "onerarrt-building",
    concat!(
        r#"<rect x="4" y="4" width="16" height="16.5" rx="1.5" "#,
        stroke!(),
        r#"/><path d="M8 8H10M14 8H16M8 12H10M14 12H16M8 16H10M14 16H16" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    SUBTITLES,
    "onerarrt-subtitles",
    concat!(
        r#"<rect x="3" y="5.5" width="18" height="13" rx="2.5" "#,
        stroke!(),
        r#"/><path d="M6.5 13H11M14 13H17.5" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    LIST,
    "onerarrt-list",
    concat!(
        r#"<path d="M8.5 7H20M8.5 12H20M8.5 17H20" "#,
        stroke!(),
        r#"/><circle cx="4.5" cy="7" r="1.1" fill="currentColor"/><circle cx="4.5" cy="12" r="1.1" fill="currentColor"/><circle cx="4.5" cy="17" r="1.1" fill="currentColor"/>"#
    )
);
icon!(
    CHECKLIST,
    "onerarrt-checklist",
    concat!(
        r#"<path d="M3.5 7L5 8.5L8 5.5M3.5 16L5 17.5L8 14.5M11.5 7H20.5M11.5 16H20.5" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    CLOCK,
    "onerarrt-clock",
    concat!(
        r#"<circle cx="12" cy="12" r="8.5" "#,
        stroke!(),
        r#"/><path d="M12 7.5V12L15 14" "#,
        stroke!(),
        "/>"
    )
);
icon!(
    SLIDERS,
    "onerarrt-sliders",
    concat!(
        r#"<path d="M4 7.5H20M4 16.5H20" "#,
        stroke!(),
        r#"/><circle cx="9" cy="7.5" r="2.5" fill="currentColor"/><circle cx="15" cy="16.5" r="2.5" fill="currentColor"/>"#
    )
);
icon!(
    USER,
    "onerarrt-user",
    concat!(
        r#"<circle cx="12" cy="8" r="3.5" "#,
        stroke!(),
        r#"/><path d="M4.5 20C4.5 16.4 7.9 14 12 14S19.5 16.4 19.5 20" "#,
        stroke!(),
        "/>"
    )
);
