//! Subtitle search for one file, with the score shown and the download retimed on arrival.

use crate::{State, components, i18n};
use rune::{El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Kit};

/// Languages offered in the panel. The code is what OpenSubtitles expects.
const LANGS: [(&str, &str); 4] = [
    ("fr", "Français"),
    ("en", "English"),
    ("es", "Español"),
    ("de", "Deutsch"),
];

/// A search box, a score for every candidate and a Download button per row.
pub fn panel(state: &State, kit: &Kit, item_id: &str) -> El {
    let lang = state.lang;
    let mut body = col()
        .w_full()
        .gap(12.0)
        .child(components::section_title(kit, i18n::t(lang, "Subtitles")));

    let mut langs = row().gap(8.0).flex_wrap().center_y();
    for (code, label) in LANGS {
        let selected = state.subtitle_lang == code;
        let code = code.to_string();
        let button = Button::new(label)
            .variant(if selected {
                ButtonVariant::Submit
            } else {
                ButtonVariant::Ghost
            })
            .on_press(move |s: &mut State| s.subtitle_lang = code.clone())
            .build(kit);
        langs = langs.child(button);
    }
    let id = item_id.to_string();
    let find = Button::new(i18n::t(lang, "Find subtitles"))
        .variant(ButtonVariant::Submit)
        .on_press(move |s: &mut State| {
            let id = id.clone();
            let code = s.subtitle_lang.clone();
            crate::client::spawn_get(
                &format!("items/{id}/subtitles/search?lang={code}"),
                |s, body| {
                    crate::responses::apply_item_subtitles(s, &body);
                },
            );
        })
        .build(kit);
    body = body.child(langs.child(find));

    if state.item_subtitles.is_empty() {
        return body.child(
            text(i18n::t(lang, "Search the provider for this file."))
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_muted),
        );
    }

    let mut list = col().w_full().gap(8.0);
    for hit in &state.item_subtitles {
        let provider = hit.provider.clone();
        let hit_id = hit.id.clone();
        let language = hit.language.clone();
        let fps = hit.fps;
        let id = item_id.to_string();
        let added = i18n::t(lang, "Subtitle added");
        let retimed = i18n::t(lang, "Subtitle added, timing adjusted");
        let download = Button::new(i18n::t(lang, "Download"))
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut State| {
                let body = serde_json::json!({
                    "provider": provider,
                    "id": hit_id,
                    "language": language,
                    "fps": fps,
                })
                .to_string();
                let path = format!("items/{}/subtitles/fetch", id);
                let added = added.clone();
                let retimed = retimed.clone();
                crate::client::spawn_post_json(&path, body, move |s: &mut State, resp: String| {
                    let adjusted = serde_json::from_str::<serde_json::Value>(&resp)
                        .map(|v| v["retimed"].as_bool().unwrap_or(false))
                        .unwrap_or(false);
                    s.status = if adjusted {
                        retimed.clone()
                    } else {
                        added.clone()
                    };
                    s.item_subtitles.clear();
                });
            })
            .build(kit);

        let mut signals = row().gap(6.0).flex_wrap().center_y();
        for (label, same) in signals_of(hit, lang) {
            let _ = same;
            signals = signals.child(components::chip(kit, label));
        }

        list = list.child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .px(12.0)
                .py(8.0)
                .radius(kit.radius.sm)
                .fill(kit.c.layer_03)
                .border(1.0, kit.c.border_base)
                .child(
                    Badge::new(format!("{}", hit.score))
                        .variant(score_variant(hit.score))
                        .build(kit),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(text(release_label(hit, lang)).truncate())
                        .child(signals),
                )
                .child(download),
        );
    }
    body.child(list)
}

/// The parts of a candidate worth showing, each with whether it agrees with the file.
fn signals_of(hit: &crate::ScoredSubtitle, lang: i18n::Lang) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mark = |same: bool| if same { "✓ " } else { "✗ " };
    if !hit.provider.is_empty() {
        out.push((hit.provider.clone(), true));
    }
    if !hit.resolution.is_empty() {
        let same = hit.same_resolution.unwrap_or(true);
        out.push((format!("{}{}", mark(same), hit.resolution), same));
    }
    if !hit.source.is_empty() {
        let same = hit.same_source.unwrap_or(true);
        out.push((format!("{}{}", mark(same), hit.source), same));
    }
    if !hit.group.is_empty() {
        out.push((
            format!("{}{}", mark(hit.same_group), hit.group),
            hit.same_group,
        ));
    }
    if let Some(fps) = hit.fps {
        let same = hit.same_fps.unwrap_or(true);
        out.push((format!("{}{:.3} fps", mark(same), fps), same));
    }
    if hit.hearing_impaired {
        out.push((i18n::t(lang, "Hard of hearing"), true));
    }
    if hit.machine_translated {
        out.push((i18n::t(lang, "Machine translated"), false));
    }
    // Subdl does not report downloads; a bare "0 downloads" reads like a warning.
    if hit.downloads > 0 {
        let count = i18n::t(
            lang,
            if hit.downloads == 1 {
                "1 download"
            } else {
                "{n} downloads"
            },
        )
        .replace("{n}", &hit.downloads.to_string());
        out.push((count, true));
    }
    out
}

fn release_label(hit: &crate::ScoredSubtitle, lang: i18n::Lang) -> String {
    if hit.release.is_empty() {
        format!(
            "{} ({})",
            i18n::t(i18n::Lang::En, "Unnamed release"),
            hit.language
        )
    } else {
        hit.release.clone()
    }
}

fn score_variant(score: u32) -> BadgeVariant {
    if score >= 80 {
        BadgeVariant::Success
    } else if score >= 60 {
        BadgeVariant::Accent
    } else {
        BadgeVariant::Neutral
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(score: u32) -> crate::ScoredSubtitle {
        crate::ScoredSubtitle {
            score,
            ..Default::default()
        }
    }

    #[test]
    fn the_score_colour_follows_the_thresholds() {
        assert_eq!(score_variant(95), BadgeVariant::Success);
        assert_eq!(score_variant(60), BadgeVariant::Accent);
        assert_eq!(score_variant(59), BadgeVariant::Neutral);
    }

    #[test]
    fn every_signal_says_whether_it_agrees() {
        let mut candidate = hit(70);
        candidate.resolution = "1080p".to_string();
        candidate.same_resolution = Some(true);
        candidate.source = "WEB-DL".to_string();
        candidate.same_source = Some(false);
        candidate.group = "AMB3R".to_string();
        candidate.same_group = true;
        candidate.fps = Some(23.976);
        candidate.same_fps = Some(true);
        candidate.provider = "OpenSubtitles".to_string();
        let signals = signals_of(&candidate, i18n::Lang::En);
        assert_eq!(signals[0], ("OpenSubtitles".to_string(), true));
        assert_eq!(signals[1], ("✓ 1080p".to_string(), true));
        assert_eq!(signals[2], ("✗ WEB-DL".to_string(), false));
        assert_eq!(signals[3], ("✓ AMB3R".to_string(), true));
        assert_eq!(signals[4], ("✓ 23.976 fps".to_string(), true));
    }
}
