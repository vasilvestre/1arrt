use crate::i18n;
use crate::{State, components};
use rune::{Cx, El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Divider, Kit, TextInput};

/// The indexer a result came from, in the same short form as the filter pills.
fn indexer_of(item: &crate::ReleaseRow) -> String {
    if item.indexer.is_empty() {
        "Indexer".to_string()
    } else {
        indexer_name(&item.indexer)
    }
}

/// Keep only the results from the picked indexer. `None` keeps every result.
fn filter_results<'a>(
    results: &'a [crate::ReleaseRow],
    want: Option<&str>,
) -> Vec<&'a crate::ReleaseRow> {
    results
        .iter()
        .filter(|item| match want {
            None => true,
            Some(want) => indexer_of(item) == want,
        })
        .collect()
}

fn indexer_name(entry: &str) -> String {
    let base = entry.split('\t').next().unwrap_or(entry);
    base.split(" (").next().unwrap_or(base).to_string()
}

fn header_row(kit: &Kit) -> El {
    let cell = |label: &str, width: Option<f32>| {
        let mut e = text(label.to_string())
            .font(kit.ty.small_medium)
            .color(kit.c.text_muted);
        if let Some(w) = width {
            e = e.w(w);
        }
        e
    };

    row()
        .w_full()
        .gap(16.0)
        .items_center()
        .px(16.0)
        .py(8.0)
        .fill(kit.c.layer_02)
        .child(header_cell(kit, "Release", None, true))
        .child(cell("Indexer", Some(120.0)))
        .child(cell("Size", Some(80.0)))
        .child(cell("Quality", Some(140.0)))
        .child(cell("", Some(64.0)))
}

fn header_cell(kit: &Kit, label: &str, width: Option<f32>, grow: bool) -> El {
    let mut e = text(label.to_string())
        .font(kit.ty.small_medium)
        .color(kit.c.text_muted);
    if let Some(w) = width {
        e = e.w(w);
    }
    if grow {
        e = e.grow(1.0);
    }
    e
}

/// Media, requests and subtitles that match the same search, from `/search/all`.
/// Nothing is drawn until one of the three has a hit.
fn cross_media(state: &State, kit: &Kit) -> Option<El> {
    let empty = state.search_media.is_empty()
        && state.search_requests.is_empty()
        && state.search_subtitles.is_empty();
    if empty {
        return None;
    }

    let mut groups = col().w_full().gap(12.0);
    if !state.search_media.is_empty() {
        let mut list = col()
            .w_full()
            .clip_rounded(kit.radius.md)
            .fill(kit.c.layer_01)
            .border(1.0, kit.c.border_muted);
        for (index, item) in state.search_media.iter().enumerate() {
            if index > 0 {
                list = list.child(Divider::horizontal().build(kit));
            }
            let year = if item.year > 0 {
                format!(" · {}", item.year)
            } else {
                String::new()
            };
            list = list.child(
                row()
                    .w_full()
                    .gap(12.0)
                    .items_center()
                    .px(16.0)
                    .py(8.0)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(item.title.clone())
                                    .font(kit.ty.ui_medium)
                                    .color(kit.c.text_base)
                                    .truncate(),
                            )
                            .child(
                                text(format!("{}{year}", item.kind))
                                    .font(kit.ty.small)
                                    .color(kit.c.text_faint),
                            ),
                    )
                    .child(
                        Badge::new("In your library")
                            .variant(BadgeVariant::Success)
                            .build(kit),
                    ),
            );
        }
        groups = groups.child(
            col()
                .w_full()
                .gap(8.0)
                .child(section_label(state, kit, "In your library"))
                .child(list),
        );
    }

    if !state.search_requests.is_empty() {
        let mut list = col().w_full().gap(4.0);
        for item in &state.search_requests {
            let year = if item.year > 0 {
                format!(" · {}", item.year)
            } else {
                String::new()
            };
            list = list.child(
                row()
                    .w_full()
                    .gap(12.0)
                    .items_center()
                    .child(
                        text(format!("{}{} · {}", item.title, year, item.kind))
                            .font(kit.ty.small)
                            .color(kit.c.text_base)
                            .truncate(),
                    )
                    .child(
                        text(item.status.clone())
                            .font(kit.ty.small)
                            .color(kit.c.text_muted),
                    ),
            );
        }
        groups = groups.child(
            col()
                .w_full()
                .gap(8.0)
                .child(section_label(state, kit, "Asked for"))
                .child(list),
        );
    }

    if !state.search_subtitles.is_empty() {
        let mut list = col().w_full().gap(4.0);
        for item in &state.search_subtitles {
            let name = item
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&item.path)
                .to_string();
            list = list.child(
                row()
                    .w_full()
                    .gap(12.0)
                    .items_center()
                    .child(
                        text(name)
                            .font(kit.ty.small)
                            .color(kit.c.text_base)
                            .truncate(),
                    )
                    .child(if item.language.is_empty() {
                        text("No language tag")
                            .font(kit.ty.text_xsmall)
                            .color(kit.c.text_faint)
                    } else {
                        components::chip(kit, item.language.clone())
                    }),
            );
        }
        groups = groups.child(
            col()
                .w_full()
                .gap(8.0)
                .child(section_label(state, kit, "Subtitles"))
                .child(list),
        );
    }

    Some(groups)
}

fn section_label(state: &State, kit: &Kit, key: &str) -> El {
    text(crate::i18n::t(state.lang, key))
        .font(kit.ty.small_medium)
        .color(kit.c.text_muted)
}

fn empty_state(kit: &Kit, lang: crate::i18n::Lang) -> El {
    col()
        .w_full()
        .items_center()
        .gap(4.0)
        .padding(32.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(
            text(i18n::t(lang, "No releases found"))
                .font(kit.ty.ui_medium)
                .color(kit.c.text_base),
        )
        .child(
            text(i18n::t(lang, "Enter a title and press Search."))
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        )
}

/// Search releases for the current input text. An empty box asks for nothing and says so,
/// rather than searching the literal word `sample`.
pub fn run(state: &mut State) {
    let q = state.search_edit.text.trim().to_string();
    if q.is_empty() {
        state.status = i18n::t(state.lang, "Type a title to search the indexers");
        return;
    }
    state.status = format!("searching {q}...");
    state.search_media.clear();
    state.search_requests.clear();
    state.search_subtitles.clear();
    crate::client::spawn_get(&format!("search?q={}", urlencode(&q)), |s, body| {
        crate::responses::apply_search_results(s, &body);
    });
    crate::client::spawn_get(&format!("search/all?q={}", urlencode(&q)), |s, body| {
        crate::responses::apply_search_all(s, &body);
    });
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let lang = state.lang;
    let input = TextInput::new(&state.search_edit)
        .on_edit(|s: &mut State| &mut s.search_edit)
        .placeholder(i18n::t(lang, "Search releases"))
        .label(i18n::t(lang, "Search"))
        .width(None)
        .build(kit);
    let search_button = Button::new(i18n::t(lang, "Search"))
        .variant(ButtonVariant::Submit)
        .on_press(run)
        .build(kit);

    let bar = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .px(16.0)
        .py(16.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(edit_input(input))
        .child(search_button);

    let mut chips = row().gap(8.0).items_center().flex_wrap();
    chips = chips.child(
        Button::new(i18n::t(lang, "All indexers"))
            .variant(if state.search_indexer.is_none() {
                ButtonVariant::Submit
            } else {
                ButtonVariant::Ghost
            })
            .on_press(|s: &mut State| s.search_indexer = None)
            .build(kit),
    );
    for indexer in &state.indexers {
        let name = indexer_name(indexer);
        let selected = state.search_indexer.as_deref() == Some(name.as_str());
        let pick = name.clone();
        chips = chips.child(
            Button::new(name)
                .variant(if selected {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Ghost
                })
                .on_press(move |s: &mut State| s.search_indexer = Some(pick.clone()))
                .build(kit),
        );
    }

    let filters = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(text("Indexers").font(kit.ty.small).color(kit.c.text_muted))
        .child(chips);
    let filters = if state.indexers.is_empty() {
        filters.child(
            text("No indexers configured")
                .font(kit.ty.small)
                .color(kit.c.text_faint),
        )
    } else {
        filters
    };

    let mut root = col().gap(16.0).child(bar).child(filters);
    if let Some(groups) = cross_media(state, kit) {
        root = root.child(groups);
    }

    let shown = filter_results(&state.search_results, state.search_indexer.as_deref());

    if shown.is_empty() {
        return root.child(if state.search_results.is_empty() {
            empty_state(kit, state.lang)
        } else {
            components::empty_state(
                kit,
                &i18n::t(state.lang, "Nothing on this indexer"),
                &i18n::t(
                    state.lang,
                    "Pick All indexers to see every result for this search.",
                ),
            )
        });
    }

    root = root.child(
        text(if shown.len() == 1 {
            "1 release".to_string()
        } else {
            format!("{} releases", shown.len())
        })
        .font(kit.ty.small)
        .color(kit.c.text_muted),
    );

    let mut table = col()
        .w_full()
        .clip_rounded(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(header_row(kit))
        .child(Divider::horizontal().build(kit));

    for (i, item) in shown.iter().enumerate() {
        if i > 0 {
            table = table.child(Divider::horizontal().build(kit));
        }

        let title = item.title.clone();
        let grabbed = title.clone();
        let release_url = if item.url.is_empty() {
            "/Videos/sample/stream?static=true".to_string()
        } else {
            item.url.clone()
        };
        let kind = if title.contains("S0") || title.contains("S1") {
            "Series"
        } else {
            "Movie"
        };
        let indexer = indexer_of(item);
        let size = format_size(item.size);
        let quality = item
            .quality_hint
            .clone()
            .unwrap_or_else(|| derive_quality(&title));

        let grab = Button::new("Grab")
            .variant(ButtonVariant::Submit)
            .on_press(move |s: &mut State| {
                if !s.downloads.iter().any(|d| d.name == grabbed) {
                    s.downloads.push(crate::DownloadRow {
                        name: grabbed.clone(),
                        ..Default::default()
                    });
                }
                s.status = format!("grabbed {grabbed}");
                let body = serde_json::json!({ "url": release_url.clone() }).to_string();
                crate::client::spawn_post_json("downloads", body, |s, resp| {
                    s.status = if resp.contains("\"ok\"") {
                        "download queued".to_string()
                    } else {
                        "download failed: check qBittorrent config".to_string()
                    };
                });
            })
            .build(kit);

        table = table.child(
            row()
                .w_full()
                .gap(16.0)
                .items_center()
                .px(16.0)
                .py(8.0)
                .hover_fill(kit.c.layer_02)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(title)
                                .font(kit.ty.ui_medium)
                                .color(kit.c.text_base)
                                .truncate(),
                        )
                        .child(text(kind).font(kit.ty.small).color(kit.c.text_faint)),
                )
                .child(
                    row()
                        .w(120.0)
                        .child(Badge::new(indexer).variant(BadgeVariant::Subtle).build(kit)),
                )
                .child(
                    text(size.to_string())
                        .w(80.0)
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                )
                .child(
                    text(quality.to_string())
                        .w(140.0)
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                )
                .child(row().w(64.0).justify_end().child(grab)),
        );
    }

    root = root.child(table);

    if !state.status.is_empty() {
        root = root.child(
            text(state.status.clone())
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );
    }

    root
}

fn edit_input(input: El) -> El {
    row().grow(1.0).child(input)
}

fn format_size(bytes: u64) -> String {
    let gb = bytes as f64 / 1_073_741_824.0;
    if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{:.0} MB", bytes as f64 / 1_048_576.0)
    }
}

fn derive_quality(title: &str) -> String {
    let upper = title.to_uppercase();
    let res = if upper.contains("2160P") || upper.contains("4K") {
        "2160p"
    } else if upper.contains("1080P") {
        "1080p"
    } else if upper.contains("720P") {
        "720p"
    } else {
        "SD"
    };
    let source = if upper.contains("BLURAY") || upper.contains("BDRIP") {
        "BluRay"
    } else if upper.contains("WEB-DL") || upper.contains("WEBDL") {
        "WEB-DL"
    } else if upper.contains("WEBRIP") {
        "WEBRip"
    } else if upper.contains("HDTV") {
        "HDTV"
    } else {
        ""
    };
    if source.is_empty() {
        res.to_string()
    } else {
        format!("{res} {source}")
    }
}

fn urlencode(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_string()
            } else {
                format!("%{:02X}", c as u32)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{filter_results, indexer_name};
    use crate::ReleaseRow;

    fn row(indexer: &str) -> ReleaseRow {
        ReleaseRow {
            title: "Test.Release.1080p".to_string(),
            indexer: indexer.to_string(),
            url: String::new(),
            size: 0,
            quality_hint: None,
        }
    }

    #[test]
    fn pills_keep_only_their_own_indexer() {
        let results = vec![row("Prowlarr (api)"), row("TorrentLeech"), row("")];
        assert_eq!(filter_results(&results, None).len(), 3);
        assert_eq!(filter_results(&results, Some("Prowlarr")).len(), 1);
        assert_eq!(filter_results(&results, Some("TorrentLeech")).len(), 1);
        // Results with no indexer still show under the neutral name, never hidden by accident.
        assert_eq!(filter_results(&results, Some("Indexer")).len(), 1);
        assert_eq!(filter_results(&results, Some("Nowhere")).len(), 0);
    }

    #[test]
    fn the_pill_text_drops_the_api_suffix() {
        assert_eq!(indexer_name("Prowlarr\tapi"), "Prowlarr");
        assert_eq!(indexer_name("Prowlarr (api)"), "Prowlarr");
        assert_eq!(indexer_name("TorrentLeech"), "TorrentLeech");
    }
}
