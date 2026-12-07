use crate::State;
use rune::{Cx, El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Divider, Kit, TextInput};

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

fn empty_state(kit: &Kit) -> El {
    col()
        .w_full()
        .items_center()
        .gap(4.0)
        .padding(32.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(
            text("No releases found")
                .font(kit.ty.ui_medium)
                .color(kit.c.text_base),
        )
        .child(
            text("Enter a title and press Search.")
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        )
}

/// Search releases for the current input text. An empty box searches the sample query,
/// so the screen always has something to show on first open.
pub fn run(state: &mut State) {
    let q = if state.search_edit.text.trim().is_empty() {
        "sample".to_string()
    } else {
        state.search_edit.text.clone()
    };
    state.status = format!("searching {q}...");
    crate::client::spawn_get(&format!("search?q={}", urlencode(&q)), |s, body| {
        crate::responses::apply_search_results(s, &body);
    });
}

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;
    let input = TextInput::new(&state.search_edit)
        .on_edit(|s: &mut State| &mut s.search_edit)
        .placeholder("Search releases")
        .label("Search")
        .width(None)
        .build(kit);
    let search_button = Button::new("Search")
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
        Badge::new("All indexers")
            .variant(BadgeVariant::Accent)
            .build(kit),
    );
    for indexer in &state.indexers {
        chips = chips.child(
            Badge::new(indexer_name(indexer))
                .variant(BadgeVariant::Subtle)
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

    if state.search_results.is_empty() {
        return root.child(empty_state(kit));
    }

    let mut table = col()
        .w_full()
        .clip_rounded(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(header_row(kit))
        .child(Divider::horizontal().build(kit));

    for (i, item) in state.search_results.iter().enumerate() {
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
        let indexer = if item.indexer.is_empty() {
            state
                .indexers
                .get(i % state.indexers.len().max(1))
                .map(|s| indexer_name(s))
                .unwrap_or_else(|| "Indexer".to_string())
        } else {
            item.indexer.clone()
        };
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
