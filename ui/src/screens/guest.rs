//! The view-only shell a guest link opens: no Manage navigation, no admin
//! chrome, just the invited title or the library and the player.

use crate::screens::{detail, episode, home, library, seasons, titles, toolbars};
use crate::theme::tokens;
use crate::{State, components, i18n};
use rune::{Cx, El, ScrollSpec, col, row, text};
use rune_kit::{Kit, Toolbar, root};

fn error_copy(code: &str) -> (&'static str, &'static str) {
    match code {
        "expired" => (
            "This link has expired.",
            "Ask the person who invited you for a new link.",
        ),
        "revoked" => (
            "This link was turned off.",
            "Ask the person who invited you if you still need access.",
        ),
        "used_up" => (
            "This link has reached its limit.",
            "Ask the person who invited you for a new link.",
        ),
        "ip_limit" => (
            "Too many viewers from your network.",
            "Wait for someone to finish watching, then try again.",
        ),
        "unreachable" => (
            "The server did not answer.",
            "Reload the page to try again.",
        ),
        _ => (
            "This link is not valid.",
            "Check that you copied the whole address.",
        ),
    }
}

pub fn error_view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let (title, message) = error_copy(&state.guest_error);
    col()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .padding(tokens::SPACE_4)
        .fill(kit.c.bg_base)
        .child(components::empty_state(kit, title, message))
}

fn time_left(expires_at: &str) -> String {
    // SQLite datetime('now') is UTC. A small parser avoids pulling chrono into wasm.
    let parts: Vec<i64> = expires_at
        .split([' ', '-', ':'])
        .filter_map(|p| p.parse().ok())
        .collect();
    if parts.len() < 6 {
        return expires_at.to_string();
    }
    let (y, m, d, hh, mm, ss) = (parts[0], parts[1], parts[2], parts[3], parts[4], parts[5]);
    // Days from civil (Howard Hinnant's algorithm), enough for a countdown.
    let days_from_civil = |y: i64, m: i64, d: i64| -> i64 {
        let y = if m <= 2 { y - 1 } else { y };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    };
    let target = days_from_civil(y, m, d) * 86400 + hh * 3600 + mm * 60 + ss;
    let now = (js_now_seconds() as i64) / 1000;
    let left = target - now;
    if left <= 0 {
        return "Expired".to_string();
    }
    let hours = left / 3600;
    let minutes = (left % 3600) / 60;
    if hours >= 24 {
        format!("{} days {} h", hours / 24, hours % 24)
    } else if hours >= 1 {
        format!("{hours} h {minutes} min")
    } else {
        format!("{minutes} min")
    }
}

#[cfg(target_arch = "wasm32")]
fn js_now_seconds() -> f64 {
    js_sys::Date::now()
}

#[cfg(not(target_arch = "wasm32"))]
fn js_now_seconds() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

fn bar(state: &State, kit: &Kit) -> El {
    let ink = kit.c.text_base;
    let label = state
        .guest
        .as_ref()
        .map(|g| g.label.clone())
        .unwrap_or_default();
    let left = state
        .guest
        .as_ref()
        .map(|g| time_left(&g.expires_at))
        .unwrap_or_default();
    let left_text = if left.is_empty() {
        "Guest access".to_string()
    } else {
        format!("Guest access ends in {left}")
    };
    let name = text("onerarrt")
        .font(rune::TextStyle::new(22.0, 800.0))
        .color(ink)
        .role("link")
        .label(i18n::t(state.lang, "Home"))
        .cursor(rune::Cursor::Pointer)
        .on_press(|s: &mut State| s.screen = crate::Screen::Home)
        .pr(20.0);
    let badge = if label.is_empty() {
        "Guest".to_string()
    } else {
        format!("Guest · {label}")
    };
    Toolbar::new()
        .leading(
            row()
                .gap(12.0)
                .items_center()
                .child(name)
                .child(text(badge).font(kit.ty.body_medium).color(kit.c.text_muted)),
        )
        .trailing(text(left_text).font(kit.ty.small).color(kit.c.text_muted))
        .build(kit)
        .label("Guest toolbar")
        .h(toolbars::WATCH_BAR_H)
        .px(tokens::PAGE_GUTTER)
}

pub fn shell(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let screen = state.screen;
    let body = match screen {
        crate::Screen::ItemDetail => detail::view(state, cx, kit),
        crate::Screen::Seasons => seasons::view(state, cx, kit),
        crate::Screen::Episode => episode::view(state, cx, kit),
        crate::Screen::Library => library::view(state, cx, kit),
        _ => home::view(state, cx, kit),
    };
    let full_bleed = titles::streaming(state)
        && match screen {
            crate::Screen::Home | crate::Screen::ItemDetail | crate::Screen::Seasons => true,
            crate::Screen::Library => titles::browsing(state),
            _ => false,
        };
    let mut content = col().w_full().gap(20.0);
    if !full_bleed {
        content = content.max_w(tokens::CONTENT_MAX_W);
    }
    if !state.status.trim().is_empty() {
        content = content.child(components::status_banner(
            kit,
            state.lang,
            &state.status,
            |s: &mut State| s.status.clear(),
        ));
    }
    if !full_bleed
        && !matches!(
            screen,
            crate::Screen::ItemDetail | crate::Screen::Seasons | crate::Screen::Episode
        )
    {
        content = content.child(components::page_header(
            kit,
            i18n::t(state.lang, crate::page_title(screen)),
            i18n::t(state.lang, crate::page_subtitle(screen)),
        ));
    }
    content = content.child(body);
    let main = col()
        .w_full()
        .h_full()
        .grow(1.0)
        .padding(if full_bleed { 0.0 } else { tokens::SPACE_4 })
        .fill(kit.c.bg_base)
        .items_center()
        .role("main")
        .label("Content")
        .scroll(ScrollSpec::default())
        .on_scroll_offset(crate::screens::titles::page_scrolled)
        .child(content);
    let bar = bar(state, kit);
    root(
        col()
            .w_full()
            .h_full()
            .child(main.pt(toolbars::WATCH_BAR_H))
            .child(bar.pin(Some(0.0), Some(0.0), Some(0.0), None)),
        Vec::new(),
    )
}
