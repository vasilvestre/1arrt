use crate::{State, components, i18n};
use rune::{Cx, El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Progress};

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let lang = state.lang;

    let active = state
        .downloads
        .iter()
        .filter(|d| d.progress > 0.0 && d.progress < 1.0)
        .count();
    let queued = state.downloads.iter().filter(|d| d.progress <= 0.0).count();
    let completed = state.downloads.iter().filter(|d| d.progress >= 1.0).count();
    let speed: u64 = state.downloads.iter().map(|d| d.dlspeed).sum();

    let mut stats = row()
        .w_full()
        .gap(32.0)
        .child(components::stat(
            kit,
            &i18n::t(lang, "Active"),
            active.to_string(),
        ))
        .child(components::stat(
            kit,
            &i18n::t(lang, "Queued"),
            queued.to_string(),
        ))
        .child(components::stat(
            kit,
            &i18n::t(lang, "Completed"),
            completed.to_string(),
        ));
    // A basic user reads the speed before the counts: it says the download is alive.
    if speed > 0 {
        stats = stats.child(components::stat(
            kit,
            &i18n::t(lang, "Down speed"),
            speed_label(speed),
        ));
    }

    let root = col().w_full().gap(20.0).child(stats);
    if state.downloads.is_empty() {
        // Grabs still explain what the pipeline did, even with an empty queue.
        return root
            .child(components::empty_state(
                kit,
                &i18n::t(lang, "Nothing downloading"),
                &i18n::t(
                    lang,
                    "Search a release and grab it to start a download. Progress shows up here.",
                ),
            ))
            .child(grabs_section(state, kit));
    }

    let mut queue = col().w_full().gap(8.0);
    for (i, d) in state.downloads.iter().enumerate() {
        let name = d.name.clone();
        let hash = d.hash.clone();
        let percent = d.progress * 100.0;
        let paused = d.state.eq_ignore_ascii_case("paused");
        let finished = d.progress >= 1.0;
        let speed = speed_label(d.dlspeed);
        let meta = download_meta(lang, d, &speed, finished);

        let mut actions = row().gap(8.0).items_center();
        // A finished torrent still seeds, and stopping it is a real action.
        {
            let (label, path) = if paused {
                (i18n::t(lang, "Resume"), "resume")
            } else {
                (i18n::t(lang, "Pause"), "pause")
            };
            let after = if paused {
                i18n::t(lang, "Download resumed")
            } else {
                i18n::t(lang, "Download paused")
            };
            actions = actions.child(
                Button::new(label)
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| {
                        let after = after.clone();
                        crate::client::spawn_post_json(
                            &format!("downloads/{hash}/{path}"),
                            "{}".to_string(),
                            move |s, _| {
                                s.status = after.clone();
                                reload(s);
                            },
                        );
                    })
                    .build(kit),
            );
        }
        let delete_hash = d.hash.clone();
        let removed = i18n::t(lang, "Download removed");
        actions = actions.child(
            Button::new(i18n::t(lang, "Remove"))
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut State| {
                    let removed = removed.clone();
                    crate::client::spawn_delete(
                        &format!("downloads/{}?files=false", delete_hash),
                        None,
                        move |s, _| {
                            s.status = removed.clone();
                            reload(s);
                        },
                    );
                })
                .build(kit),
        );

        let progress_bar = Progress::new(Some(d.progress as f32))
            .label(if paused {
                format!("{percent:.0}% · {}", i18n::t(lang, "paused"))
            } else {
                format!("{percent:.0}%")
            })
            .build(kit);
        queue = queue.child(
            col()
                .w_full()
                .gap(8.0)
                .padding(14.0)
                .radius(kit.radius.md)
                .fill(kit.c.layer_02)
                .key(format!("download-{i}"))
                .child(
                    col()
                        .w_full()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(name)
                                .font(kit.ty.body_medium)
                                .color(kit.c.text_base)
                                .truncate(),
                        )
                        .child(
                            text(meta.join(" · "))
                                .font(kit.ty.small)
                                .color(kit.c.text_muted),
                        ),
                )
                // The bar shrinks, the buttons keep their size, so nothing runs off
                // the card however long the release name is.
                .child(
                    row()
                        .w_full()
                        .gap(12.0)
                        .items_center()
                        .child(row().grow(1.0).min_w(0.0).child(progress_bar))
                        .child(actions),
                ),
        );
    }

    root.child(queue).child(grabs_section(state, kit))
}

/// What the pipeline grabbed and where it stands before it reaches the library.
fn grabs_section(state: &State, kit: &Kit) -> El {
    let mut section = col().w_full().gap(8.0);
    if state.grabs.is_empty() {
        return section;
    }
    let lang = state.lang;
    section = section.child(components::section_title(
        kit,
        i18n::t(lang, "Recent grabs · {n}").replace("{n}", &state.grabs.len().to_string()),
    ));
    for (i, grab) in state.grabs.iter().enumerate() {
        let state_word = i18n::t(lang, &grab.state);
        let detail = match &grab.error {
            Some(error) => format!("{state_word} · {error}"),
            None => state_word,
        };
        section = section.child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .padding(12.0)
                .radius(kit.radius.sm)
                .fill(kit.c.layer_01)
                .key(format!("grab-{i}"))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(grab.title.clone())
                                .font(kit.ty.small)
                                .color(kit.c.text_base)
                                .truncate(),
                        )
                        .child(
                            text(detail)
                                .font(kit.ty.text_xsmall)
                                .color(kit.c.text_muted),
                        ),
                )
                .child(
                    text(format!("{:.0}%", grab.progress * 100.0))
                        .font(kit.ty.small)
                        .color(kit.c.text_faint),
                ),
        );
    }
    section
}

fn reload(state: &mut State) {
    crate::client::spawn_get("downloads", |s, body| {
        crate::responses::apply_downloads(s, &body);
    });
}

/// Size, state, time left, speed, seeds and ratio, in the order a user reads them.
fn download_meta(
    lang: i18n::Lang,
    d: &crate::DownloadRow,
    speed: &str,
    finished: bool,
) -> Vec<String> {
    let mut meta = vec![format_size(d.size)];
    if !d.state.is_empty() {
        // The client speaks English enum names; the reader does not.
        meta.push(i18n::t(lang, &d.state));
    }
    if let Some(eta) = eta_label(lang, d.eta).filter(|_| !finished) {
        meta.push(eta);
    }
    if !speed.is_empty() && !finished {
        meta.push(speed.to_string());
    }
    if d.seeds > 0 {
        meta.push(i18n::t(lang, "{n} seeds").replace("{n}", &d.seeds.to_string()));
    }
    if d.ratio > 0.0 {
        meta.push(i18n::t(lang, "ratio {r}").replace("{r}", &format!("{:.2}", d.ratio)));
    }
    meta
}

/// Bytes per second in a form a user reads, empty when nothing moves.
fn speed_label(bytes_per_second: u64) -> String {
    if bytes_per_second == 0 {
        return String::new();
    }
    let mb = bytes_per_second as f64 / 1_048_576.0;
    if mb >= 1.0 {
        format!("{mb:.1} MB/s")
    } else {
        format!("{:.0} KB/s", bytes_per_second as f64 / 1024.0)
    }
}

/// How long a download has left, or `None` when the client does not know (`eta <= 0`).
fn eta_label(lang: i18n::Lang, eta: i64) -> Option<String> {
    if eta <= 0 {
        return None;
    }
    let minutes = eta / 60;
    Some(match minutes {
        0 => i18n::t(lang, "less than a minute left"),
        1 => i18n::t(lang, "about a minute left"),
        m if m < 60 => i18n::t(lang, "{n} min left").replace("{n}", &m.to_string()),
        m => i18n::t(lang, "{n} h {m} min left")
            .replace("{n}", &(m / 60).to_string())
            .replace("{m}", &format!("{:02}", m % 60)),
    })
}

fn format_size(bytes: u64) -> String {
    let gb = bytes as f64 / 1_073_741_824.0;
    if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{:.0} MB", bytes as f64 / 1_048_576.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{eta_label, speed_label};

    #[test]
    fn eta_reads_as_time_left() {
        use crate::i18n::Lang;
        assert_eq!(eta_label(Lang::En, 0), None);
        assert_eq!(eta_label(Lang::En, -1), None);
        assert_eq!(
            eta_label(Lang::En, 30).as_deref(),
            Some("less than a minute left")
        );
        assert_eq!(
            eta_label(Lang::En, 60).as_deref(),
            Some("about a minute left")
        );
        assert_eq!(eta_label(Lang::En, 600).as_deref(), Some("10 min left"));
        assert_eq!(
            eta_label(Lang::En, 3_600).as_deref(),
            Some("1 h 00 min left")
        );
        assert_eq!(
            eta_label(Lang::Fr, 3_600).as_deref(),
            Some("1 h 00 min restantes")
        );
    }

    #[test]
    fn speed_stays_silent_when_nothing_moves() {
        assert_eq!(speed_label(0), "");
        assert_eq!(speed_label(300), "0 KB/s");
        assert_eq!(speed_label(900), "1 KB/s");
        assert_eq!(speed_label(3 * 1_048_576), "3.0 MB/s");
    }
}
