//! The two top bars of the shell: Watch's, floating over the page, and Manage's, a band
//! above it, with the account menu they share.

use super::search;
use crate::theme::tokens;
use crate::{Screen, State, catalog, i18n, icons, theme};
use rune::{El, col, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit, Menu, MenuItem, Placement, TextInput, Toolbar};

/// Watch keeps the player-first chrome: one slim toolbar holding the Home/library
/// switch, the door back into Manage and the account menu, so posters own the page.
pub fn watch(kit: &Kit, state: &State, layer: &mut Vec<El>) -> El {
    let ink = kit.c.text_base;
    let name = text("onerarrt")
        .font(rune::TextStyle::new(22.0, 800.0))
        .color(ink)
        .role("link")
        .label(i18n::t(state.lang, "Home"))
        .cursor(rune::Cursor::Pointer)
        .on_press(|s: &mut State| s.screen = Screen::Home)
        .pr(20.0);
    // The sections as words beside the name, not tabs: the bright one is where you are.
    let here = |kind: &str| {
        if kind == "Home" {
            state.screen == Screen::Home
        } else {
            state.screen != Screen::Home && state.library_filter == kind
        }
    };
    let links = std::iter::once("Home").chain(catalog::KINDS).map(|kind| {
        let on = here(kind);
        text(i18n::t(state.lang, kind))
            .font(if on { kit.ty.body_medium } else { kit.ty.body })
            .color(if on { ink } else { ink.alpha(0.7) })
            .role("link")
            .cursor(rune::Cursor::Pointer)
            .hover_scale(1.04)
            .on_press(move |s: &mut State| {
                if kind == "Home" {
                    s.screen = Screen::Home;
                } else {
                    s.library_filter = kind.to_string();
                    s.screen = Screen::Library;
                }
            })
    });
    // The search is an icon until asked for, then a field that takes Library along with it.
    let search = if state.search_open || !state.library_query.text.is_empty() {
        let placeholder = i18n::t(state.lang, "Search the library");
        TextInput::new(&state.library_query)
            .on_edit(|s: &mut State| &mut s.library_query)
            .on_change(|s: &mut State, tx: &mut rune::Tx| {
                s.remote_dirty = true;
                s.screen = Screen::Library;
                tx.wake_after(std::time::Duration::ZERO);
            })
            .on_focus_change(|s: &mut State, focused, _: &mut rune::Tx| {
                if !focused && s.library_query.text.is_empty() {
                    s.search_open = false;
                }
            })
            .placeholder(placeholder.clone())
            .label(placeholder)
            .leading_icon(&icons::SEARCH)
            .width(Some(260.0))
            .build(kit)
            .key(WATCH_SEARCH)
    } else {
        IconButton::new(&icons::SEARCH)
            .variant(IconButtonVariant::Ghost)
            .label(i18n::t(state.lang, "Search"))
            .on_press(|s: &mut State, tx: &mut rune::Tx| {
                s.search_open = true;
                tx.focus_when_shown(WATCH_SEARCH, false);
            })
            .build(kit)
    };
    let bar = Toolbar::new()
        .leading(row().gap(18.0).items_center().child(name).children(links))
        .trailing(
            row()
                .gap(8.0)
                .items_center()
                .child(search)
                .child(account_menu(kit, state, layer)),
        )
        .build(kit)
        .label("Watch toolbar")
        .h(WATCH_BAR_H)
        .px(tokens::PAGE_GUTTER);
    // At the top of the page the bar has no band: the page, and its wash, show through. Once
    // the page scrolls under it, a band keeps its words off the content.
    if state.page_y > 0.0 {
        bar.fill(kit.c.bg_base.alpha(0.92))
    } else {
        bar
    }
}

/// Height of the Watch bar, which floats over the top of the page.
pub const WATCH_BAR_H: f32 = 64.0;
/// Key of the Watch bar's search field, focused as the icon opens it.
const WATCH_SEARCH: &str = "watch-search";

/// A toolbar band sitting on the page rather than in it: one elevation step up, closed by a
/// hairline, so the canvas stops looking like the content's own background.
fn bar_with_edge(kit: &Kit, bar: El) -> El {
    col()
        .w_full()
        .child(bar.fill(kit.c.layer_01))
        .child(row().w_full().h(1.0).fill(kit.c.border_muted))
}

/// The account chip both toolbars share: layout, appearance, and the way into Settings.
fn account_menu(kit: &Kit, state: &State, layer: &mut Vec<El>) -> El {
    let trigger = IconButton::new(&icons::USER)
        .variant(IconButtonVariant::Ghost)
        .label("Account")
        .expanded(state.profile_open)
        .on_press(|s: &mut State| s.profile_open = !s.profile_open)
        .build(kit);
    let mut menu = Menu::new("account")
        .label("Account")
        .trigger(trigger)
        .placement(Placement::BottomEnd)
        .open(state.profile_open)
        .on_close(|s: &mut State| s.profile_open = false)
        .group_label("Layout");
    for name in theme::LAYOUTS {
        menu = menu.item(
            MenuItem::new(name)
                .checked(state.ui_layout == name)
                .on_select(move |s: &mut State| {
                    s.ui_layout = name.to_string();
                    s.profile_open = false;
                }),
        );
    }
    menu = menu.separator().group_label("Appearance");
    for (label, dark) in [("Dark", true), ("Light", false)] {
        menu = menu.item(
            MenuItem::new(label)
                .checked(state.ui_dark == dark)
                .on_select(move |s: &mut State| {
                    s.ui_dark = dark;
                    s.profile_open = false;
                }),
        );
    }
    menu.separator()
        .item(
            MenuItem::new("Manage library")
                .icon(&icons::STACK)
                .on_select(|s: &mut State| {
                    s.screen = Screen::Discover;
                    s.profile_open = false;
                }),
        )
        .item(
            MenuItem::new("Settings")
                .icon(&icons::SLIDERS)
                .on_select(|s: &mut State| {
                    s.screen = Screen::Settings;
                    s.profile_open = false;
                }),
        )
        .build(kit, layer)
}

/// The Manage toolbar: release search in the middle, account menu on the right.
pub fn manage(kit: &Kit, state: &State, layer: &mut Vec<El>) -> El {
    // On the Search screen the page owns the box; a second editor bound to the same
    // text would eat every keystroke but the first.
    let center = if state.screen == Screen::Search {
        row()
    } else {
        row().child(
            TextInput::new(&state.search_edit)
                .on_edit(|s: &mut State| &mut s.search_edit)
                .placeholder(i18n::t(state.lang, "Search releases"))
                .leading_icon(&icons::SEARCH)
                .plain()
                .width(Some(420.0))
                .on_submit(|s: &mut State, _| {
                    s.screen = Screen::Search;
                    search::run(s);
                })
                .build(kit),
        )
    };
    let bar = Toolbar::new()
        .center(center)
        .trailing(account_menu(kit, state, layer))
        .build(kit);
    bar_with_edge(kit, bar.label("Manage toolbar"))
}
