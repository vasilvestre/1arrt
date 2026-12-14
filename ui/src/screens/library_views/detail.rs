use crate::screens::titles;
use crate::theme::tokens;
use crate::{Credit, LibraryItem, State, components, format_time, i18n};
use rune::{Cx, El, SurfaceFit, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

const MODES: [&str; 5] = ["all", "future", "first", "latest", "none"];

/// Mark items watched or not, here and on the server. Unwatching also clears the
/// resume point, so the next Play starts from the beginning.
pub fn mark_watched(state: &mut State, ids: &[String], watched: bool) {
    for item in state
        .library
        .iter_mut()
        .filter(|item| ids.contains(&item.id))
    {
        item.watched = watched;
        item.resume_seconds = 0.0;
        let body = serde_json::json!({"position_seconds": 0.0, "watched": watched}).to_string();
        crate::client::spawn_post_json(&format!("items/{}/playback", item.id), body, |_, _| {});
    }
}

/// The back link above a movie or series page.
pub fn back_button(state: &State, kit: &Kit) -> El {
    let target = state.back_screen;
    let button = Button::new(format!("← {}", crate::i18n::t(state.lang, target.slug())))
        .variant(ButtonVariant::GhostMuted)
        .on_press(move |s: &mut State| s.screen = target)
        .build(kit);
    row().w_full().child(button)
}

/// Play, or resume and restart when the item was started.
pub fn play_buttons(state: &State, kit: &Kit, item: &LibraryItem) -> El {
    let id = item.id.clone();
    let lang = state.lang;
    let mut buttons = row().gap(8.0);
    if item.in_progress() {
        buttons = buttons
            .child(
                Button::new(
                    crate::i18n::t(lang, "Resume at {t}")
                        .replace("{t}", &format_time(item.resume_seconds)),
                )
                .variant(ButtonVariant::Contrast)
                .on_press({
                    let id = id.clone();
                    move |s: &mut State| crate::screens::player::open(s, id.clone())
                })
                .build(kit),
            )
            .child(
                Button::new(crate::i18n::t(lang, "Play from start"))
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| {
                        crate::screens::player::open_from_start(s, id.clone())
                    })
                    .build(kit),
            );
    } else {
        buttons = buttons.child(
            Button::new(crate::i18n::t(lang, "Play"))
                .variant(ButtonVariant::Contrast)
                .on_press(move |s: &mut State| crate::screens::player::open(s, id.clone()))
                .build(kit),
        );
    }
    buttons
}

/// A title's page head in the streaming layout: the hero banner of `item` (backdrop, then its
/// clip; logo, genres and synopsis) playing `play`, its second pill marking `ids` watched, or
/// unwatched once they all are.
pub fn banner(
    state: &State,
    kit: &Kit,
    item: &LibraryItem,
    title: &str,
    facts: &str,
    play: &LibraryItem,
    ids: Vec<String>,
) -> El {
    let lang = state.lang;
    let details = state.details.as_ref();
    let overview = details.and_then(|d| d.overview.clone()).unwrap_or_default();
    let genres = details.map(|d| d.genres.clone()).unwrap_or_default();
    let backdrop = state.backdrop(item);
    let logo = state.logo(item);
    let play_label = if play.in_progress() {
        i18n::t(lang, "Resume at {t}").replace("{t}", &format_time(play.resume_seconds))
    } else {
        i18n::t(lang, "Play")
    };
    let watched = state
        .library
        .iter()
        .filter(|item| ids.contains(&item.id))
        .all(|item| item.watched);
    let toggle = match (ids.len() > 1, watched) {
        (true, true) => "Mark all unwatched",
        (true, false) => "Mark all watched",
        (false, true) => "Mark unwatched",
        (false, false) => "Mark watched",
    };
    let info = format!(
        "{}  {}",
        if watched { "↺" } else { "✓" },
        i18n::t(lang, toggle)
    );
    let play_id = play.id.clone();
    components::hero_banner(
        kit,
        components::Hero {
            badge: "",
            title,
            logo: logo.as_ref(),
            facts,
            genres: &genres,
            overview: &overview,
            backdrop: backdrop.as_ref(),
            clip: titles::hero_clip(state, item),
            at: 0,
            count: 1,
            play: &play_label,
            info: &info,
        },
        tokens::PAGE_GUTTER,
        move |s: &mut State| crate::screens::player::open(s, play_id.clone()),
        move |s: &mut State| mark_watched(s, &ids, !watched),
        |_: &mut State, _| {},
    )
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let selected = state
        .selected_item
        .as_ref()
        .and_then(|id| state.library.iter().find(|candidate| &candidate.id == id));
    let Some(item) = selected else {
        return col()
            .gap(16.0)
            .child(back_button(state, kit))
            .child(components::empty_state(
                kit,
                "Item not found",
                "It may have been removed by the last scan.",
            ));
    };
    let details = state.details.as_ref();
    let lang = state.lang;

    let watched = item.watched;
    let ids = vec![item.id.clone()];
    let toggle_watched = Button::new(crate::i18n::t(
        lang,
        if watched {
            "Mark unwatched"
        } else {
            "Mark watched"
        },
    ))
    .variant(ButtonVariant::Ghost)
    .on_press(move |s: &mut State| mark_watched(s, &ids, !watched))
    .build(kit);

    // The facts a viewer cares about first: when it is from, how long it runs,
    // how it was received. Disk size comes last because it says little about the content.
    let mut facts = row().gap(32.0);
    if let Some(year) = item
        .year
        .filter(|year| *year > 0)
        .map(|year| year.to_string())
        .or_else(|| {
            details
                .and_then(|d| d.release_date.as_deref())
                .filter(|date| date.len() >= 4)
                .map(|date| date[0..4].to_string())
        })
    {
        facts = facts.child(components::stat(kit, &i18n::t(lang, "Year"), year));
    }
    if let Some(runtime) = details.and_then(|d| d.runtime_minutes) {
        facts = facts.child(components::stat(
            kit,
            &i18n::t(lang, "Duration"),
            runtime_label(runtime),
        ));
    }
    if let Some(vote) = details
        .and_then(|d| d.vote_average)
        .filter(|vote| *vote > 0.0)
    {
        facts = facts.child(components::stat(
            kit,
            &i18n::t(lang, "Rating"),
            format!("{vote:.1} / 10"),
        ));
    }
    if watched {
        facts = facts.child(components::stat(
            kit,
            &i18n::t(lang, "Status"),
            i18n::t(lang, "Watched"),
        ));
    }
    if let Some(added) = details.and_then(|d| d.added_at.as_deref()) {
        facts = facts.child(components::stat(
            kit,
            &i18n::t(lang, "Added"),
            crate::stamp_label(added),
        ));
    }

    let streaming = titles::streaming(state);
    // The banner shows the genres itself.
    let mut labels: Vec<El> = details
        .filter(|_| !streaming)
        .map(|d| {
            d.genres
                .iter()
                .map(|genre| components::chip(kit, genre.clone()))
                .collect()
        })
        .unwrap_or_default();
    if let Some(status) = details
        .and_then(|d| d.status.as_deref())
        .filter(|status| !status.is_empty())
    {
        labels.push(components::chip(kit, i18n::t(lang, status)));
    }
    if let Some(quality) = details
        .and_then(|d| d.quality_profile.as_deref())
        .filter(|quality| !quality.is_empty())
    {
        labels.push(components::chip(
            kit,
            format!("{} · {quality}", i18n::t(lang, "Profile")),
        ));
    }
    if details.and_then(|d| d.monitored) == Some(false) {
        labels.push(components::chip(kit, i18n::t(lang, "Not monitored")));
    }
    let page = if streaming {
        let title = details
            .and_then(|d| d.title.clone())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| item.title.clone());
        let tagline = details.and_then(|d| d.tagline.clone()).unwrap_or_default();
        let mut under = col()
            .w_full()
            .gap(16.0)
            .px(tokens::PAGE_GUTTER)
            .child(facts);
        if !labels.is_empty() {
            under = under.child(row().flex_wrap().gap(8.0).children(labels));
        }
        // The banner plays or resumes; starting over stays a click away.
        if item.in_progress() {
            let id = item.id.clone();
            under = under.child(
                row().child(
                    Button::new(crate::i18n::t(lang, "Play from start"))
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| {
                            crate::screens::player::open_from_start(s, id.clone())
                        })
                        .build(kit),
                ),
            );
        }
        col()
            .w_full()
            .gap(24.0)
            .child(components::ambient(
                kit,
                state.wash(item).as_ref(),
                &item.id,
            ))
            .child(
                back_button(state, kit)
                    .px(tokens::PAGE_GUTTER)
                    .pt(tokens::SPACE_2),
            )
            .child(banner(
                state,
                kit,
                item,
                &title,
                &tagline,
                item,
                vec![item.id.clone()],
            ))
            .child(under)
    } else {
        let mut info = col().grow(1.0).gap(20.0).child(
            text(
                details
                    .and_then(|d| d.title.clone())
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| item.title.clone()),
            )
            .font(TextStyle::new(28.0, 600.0).lh(36.0))
            .color(kit.c.text_base)
            .wrap(),
        );
        if let Some(tagline) = details
            .and_then(|d| d.tagline.as_deref())
            .filter(|tagline| !tagline.is_empty())
        {
            info = info.child(
                text(tagline.to_string())
                    .font(kit.ty.body)
                    .color(kit.c.text_faint)
                    .wrap(),
            );
        }
        info = info.child(facts);

        if !labels.is_empty() {
            info = info.child(row().flex_wrap().gap(8.0).children(labels));
        }

        // The synopsis is the slowest thing on the page: hold its place instead of shifting.
        if details.is_none() && state.caps.tmdb {
            info = info.child(components::skeleton_lines(kit, 3));
        }
        if let Some(overview) = details
            .and_then(|d| d.overview.as_deref())
            .filter(|overview| !overview.is_empty())
        {
            info = info.child(
                text(overview.to_string())
                    .font(kit.ty.body)
                    .color(kit.c.text_muted)
                    .wrap(),
            );
        }
        info = info.child(play_buttons(state, kit, item).child(toggle_watched));

        col()
            .w_full()
            .gap(24.0)
            .child(back_button(state, kit))
            .child(
                row()
                    .w_full()
                    .gap(32.0)
                    .child(poster(kit, &item.title, state.poster(item)))
                    .child(info),
            )
    };
    let gutter = if streaming { tokens::PAGE_GUTTER } else { 0.0 };
    let mut rest = col().w_full().gap(24.0).px(gutter);

    if let Some(credits) = details.filter(|d| !d.cast.is_empty()) {
        rest = rest.child(people_section(kit, &i18n::t(lang, "Cast"), &credits.cast));
    }
    if let Some(credits) = details.filter(|d| !d.crew.is_empty()) {
        rest = rest.child(people_section(kit, &i18n::t(lang, "Crew"), &credits.crew));
    }
    if state.guest.is_none() {
        rest = rest.child(super::subtitle_panel::panel(state, kit, &item.id));
        if state.caps.arr {
            rest = rest.child(manage_section(kit, item, lang));
        }
        rest = rest.child(
            text(item.path.clone())
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_faint)
                .truncate(),
        );
    }
    if streaming {
        rest = rest.pb(tokens::SPACE_4 * 2.0);
    }
    page.child(rest)
}

/// "1 h 52 min" for 112, "52 min" below an hour.
fn runtime_label(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, _) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// A titled row of people: photos for the cast, name and role for the crew.
fn people_section(kit: &Kit, title: &str, credits: &[Credit]) -> El {
    let people: Vec<El> = credits
        .iter()
        .map(|credit| {
            components::person_card(kit, &credit.name, &credit.role, credit.photo_url.clone())
        })
        .collect();
    col()
        .w_full()
        .gap(12.0)
        .child(components::section_title(kit, title))
        .child(row().w_full().flex_wrap().gap(16.0).children(people))
}

/// Download settings for the item: which releases the pipeline keeps looking for.
fn manage_section(kit: &Kit, item: &LibraryItem, lang: i18n::Lang) -> El {
    let mut modes = row().gap(8.0);
    for mode in MODES {
        let id = item.id.clone();
        modes = modes.child(
            Button::new(crate::i18n::t(lang, mode_label(mode)))
                .variant(if mode == item.monitor_mode {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |_: &mut State| {
                    let body = serde_json::json!({"mode": mode}).to_string();
                    let id = id.clone();
                    crate::client::spawn_post_json(
                        &format!("items/{id}/monitor"),
                        body,
                        move |s, resp| {
                            if resp.contains("\"ok\"") {
                                if let Some(item) = s.library.iter_mut().find(|i| i.id == id) {
                                    item.monitor_mode = mode.to_string();
                                }
                                s.status = format!("monitor mode set to {mode}");
                            } else {
                                s.status = format!("monitor update failed: {resp}");
                            }
                        },
                    );
                })
                .build(kit),
        );
    }
    col()
        .w_full()
        .gap(12.0)
        .padding(20.0)
        .radius(kit.radius.lg)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(components::section_title(
            kit,
            &crate::i18n::t(lang, "Manage"),
        ))
        .child(
            text(crate::i18n::t(
                lang,
                "Monitor mode: which releases the download pipeline keeps looking for.",
            ))
            .font(kit.ty.small)
            .color(kit.c.text_muted),
        )
        .child(modes)
}

/// The words a monitor mode reads as, so the value stays machine readable.
fn mode_label(mode: &str) -> &'static str {
    match mode {
        "all" => "All releases",
        "future" => "Future only",
        "first" => "First only",
        "latest" => "Latest only",
        _ => "None",
    }
}

/// A large poster, over the initial while it loads or when there is none.
pub fn poster(kit: &Kit, title: &str, url: Option<String>) -> El {
    let initial = title
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let picture = el()
        .w(200.0)
        .h(300.0)
        .radius(kit.radius.lg)
        .fill(kit.c.layer_02)
        .border(1.0, kit.c.border_muted)
        .items_center()
        .justify_center()
        .child(
            text(initial)
                .font(TextStyle::new(56.0, 700.0))
                .color(kit.c.text_faint),
        );
    match url {
        Some(url) => picture.web_image_fit(url, SurfaceFit::Fill),
        None => picture,
    }
}

#[cfg(test)]
mod tests {
    use super::runtime_label;

    #[test]
    fn runtime_reads_as_hours_and_minutes() {
        assert_eq!(runtime_label(52), "52 min");
        assert_eq!(runtime_label(60), "1 h");
        assert_eq!(runtime_label(112), "1 h 52 min");
    }
}
