use crate::{Credit, State, components, format_size, i18n};
use rune::{Cx, El, SurfaceFit, TextStyle, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::detail::{mark_watched, play_buttons};

/// `S01E03` for season 1, episode 3. Season numbers are padded so the label keeps a
/// steady width across a season.
fn episode_code(season: i64, episode: i64) -> String {
    format!("S{season:02}E{episode:02}")
}

/// The page for one episode file: still, synopsis, facts, playback, guest cast and crew.
/// It is the episode counterpart of the movie page, for viewers who browse by episode.
pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let lang = state.lang;
    let selected = state
        .selected_item
        .as_ref()
        .and_then(|id| state.library.iter().find(|candidate| &candidate.id == id));
    let Some(item) = selected else {
        return col()
            .gap(16.0)
            .child(back_to_seasons(state, kit))
            .child(components::empty_state(
                kit,
                &i18n::t(lang, "Episode not found"),
                &i18n::t(lang, "It may have been removed by the last scan."),
            ));
    };
    let details = state.episode_details.as_ref();
    let code = details
        .map(|d| (d.season, d.episode))
        .or_else(|| Some((item.season?, item.episode?)))
        .map(|(season, episode)| episode_code(season, episode));
    // A file can sit at an episode number the provider does not list (a two-part
    // special, for instance). Say the number instead of a bare "Episode".
    let number = details
        .map(|d| d.episode)
        .filter(|episode| *episode > 0)
        .or(item.episode);
    let name = details
        .and_then(|d| d.name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| match number {
            Some(episode) => i18n::t(lang, "Episode {n}").replace("{n}", &episode.to_string()),
            None => i18n::t(lang, "Episode"),
        });
    let unlisted = details
        .map(|d| d.has_tmdb && d.name.as_deref().unwrap_or("").is_empty())
        .unwrap_or(false);

    let mut head = row().w_full().gap(20.0).child(still(
        kit,
        details.and_then(|d| d.still_url.clone()),
        code.as_deref().unwrap_or(""),
    ));
    let series = details
        .and_then(|d| d.series_title.clone())
        .unwrap_or_else(|| item.title.clone());
    let where_from = match &code {
        Some(code) => format!("{code} · {series}"),
        None => series,
    };
    let mut info = col().grow(1.0).gap(16.0).child(
        text(where_from)
            .font(kit.ty.small)
            .color(kit.c.text_faint)
            .wrap(),
    );
    info = info.child(
        text(name)
            .font(TextStyle::new(28.0, 600.0).lh(36.0))
            .color(kit.c.text_base)
            .wrap(),
    );
    if unlisted {
        info = info.child(
            text(i18n::t(
                lang,
                "The provider lists no episode at this number, so there is no synopsis.",
            ))
            .font(kit.ty.text_xsmall)
            .color(kit.c.text_muted)
            .wrap(),
        );
    }

    // The same facts a film page shows, in the same order: when it aired, how long
    // it runs, how it was received, then the file itself.
    let mut facts = row().flex_wrap().gap(32.0);
    if let Some(air_date) = details
        .and_then(|d| d.air_date.as_deref())
        .filter(|date| !date.is_empty())
    {
        facts = facts.child(components::stat(
            kit,
            &i18n::t(lang, "Aired"),
            crate::date_label(air_date),
        ));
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
    if let Some(size) = details.and_then(|d| d.size).filter(|size| *size > 0) {
        facts = facts.child(components::stat(
            kit,
            &i18n::t(lang, "Size"),
            format_size(size),
        ));
    }
    if item.watched {
        facts = facts.child(components::stat(
            kit,
            &i18n::t(lang, "Status"),
            i18n::t(lang, "Watched"),
        ));
    }
    info = info.child(facts);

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

    let watched = item.watched;
    let ids = vec![item.id.clone()];
    let toggle_watched = Button::new(i18n::t(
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
    info = info.child(play_buttons(state, kit, item).child(toggle_watched));
    head = head.child(info);

    let mut page = col()
        .w_full()
        .gap(24.0)
        .child(back_to_seasons(state, kit))
        .child(head);
    if let Some(cast) = details.filter(|d| !d.cast.is_empty()) {
        page = page.child(people_section(
            kit,
            &i18n::t(lang, "Guest cast"),
            &cast.cast,
        ));
    }
    if let Some(crew) = details.filter(|d| !d.crew.is_empty()) {
        page = page.child(people_section(kit, &i18n::t(lang, "Crew"), &crew.crew));
    }
    page = page.child(super::subtitle_panel::panel(state, kit, &item.id));
    page.child(
        text(item.path.clone())
            .font(kit.ty.text_xsmall)
            .color(kit.c.text_faint)
            .truncate(),
    )
}

/// The seasons list is one click back, whether the viewer arrived from it or from a link.
fn back_to_seasons(state: &State, kit: &Kit) -> El {
    let series = state
        .episode_details
        .as_ref()
        .and_then(|d| d.series_title.clone())
        .unwrap_or_else(|| crate::i18n::t(state.lang, "Seasons").to_string());
    let button = Button::new(format!("← {series}"))
        .variant(ButtonVariant::GhostMuted)
        .on_press(|s: &mut State| s.screen = crate::Screen::Seasons)
        .build(kit);
    row().child(button)
}

/// The episode still, 16:9, empty while it loads or when TMDB has none.
fn still(kit: &Kit, url: Option<String>, placeholder: &str) -> El {
    let picture = el()
        .w(STILL_W)
        .h(STILL_W * 9.0 / 16.0)
        .radius(kit.radius.lg)
        .fill(kit.c.layer_02)
        .border(1.0, kit.c.border_muted)
        .center()
        .child(
            text(placeholder.to_string())
                .font(kit.ty.small)
                .color(kit.c.text_faint),
        );
    match url {
        Some(url) => picture.web_image_fit(url, SurfaceFit::Fill),
        None => picture,
    }
}

/// "1 h 52 min" for 112, "52 min" below an hour.
fn runtime_label(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, _) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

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

/// Wide enough for a 16:9 still that reads at a glance next to the title.
const STILL_W: f32 = 320.0;

#[cfg(test)]
mod tests {
    use super::{episode_code, runtime_label};

    #[test]
    fn episode_code_pads_season_and_episode() {
        assert_eq!(episode_code(1, 3), "S01E03");
        assert_eq!(episode_code(12, 24), "S12E24");
    }

    #[test]
    fn runtime_reads_in_hours_and_minutes() {
        assert_eq!(runtime_label(52), "52 min");
        assert_eq!(runtime_label(60), "1 h");
        assert_eq!(runtime_label(112), "1 h 52 min");
    }
}
