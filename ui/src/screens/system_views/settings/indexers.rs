//! The trackers searched for releases.

use super::group;
use crate::State;
use rune::{El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Divider, Field, Kit, TextInput};

pub fn view(state: &State, kit: &Kit) -> El {
    let name_edit = &state.indexer_name;
    let url_edit = &state.indexer_url;
    let api_key_edit = &state.indexer_key;

    let name_field = Field::new()
        .label("Name")
        .prefix("A short label, such as the tracker name.")
        .control(
            TextInput::new(name_edit)
                .on_edit(|s: &mut State| &mut s.indexer_name)
                .label("Name")
                .placeholder("My Indexer")
                .width(None)
                .build(kit),
        )
        .build(kit);

    let url_field = Field::new()
        .label("URL")
        .prefix("The indexer base URL, including the API path.")
        .control(
            TextInput::new(url_edit)
                .on_edit(|s: &mut State| &mut s.indexer_url)
                .label("URL")
                .placeholder("https://indexer.example/api")
                .width(None)
                .build(kit),
        )
        .build(kit);

    let api_key_field = Field::new()
        .label("API key")
        .prefix("Sent as the API key for every search request.")
        .suffix("Stored locally. The key is never shown in the list.")
        .control(
            TextInput::new(api_key_edit)
                .on_edit(|s: &mut State| &mut s.indexer_key)
                .label("API key")
                .placeholder("Paste the API key")
                .secure()
                .width(None)
                .build(kit),
        )
        .build(kit);

    let add_button = Button::new("Add indexer")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| {
            let name = s.indexer_name.text.trim().to_string();
            let url = s.indexer_url.text.trim().to_string();
            if name.is_empty() {
                s.status = "Add an indexer name first.".to_string();
            } else if url.is_empty() {
                s.status = "Add the indexer URL next.".to_string();
            } else {
                let body = serde_json::json!({
                    "name": name,
                    "kind": s.indexer_kind,
                    "url": url,
                    "api_key": s.indexer_key.text.trim(),
                })
                .to_string();
                crate::client::spawn_post_json("indexers", body, |s, _resp| {
                    s.status = "Indexer saved. Refreshing list.".to_string();
                    crate::client::spawn_get("indexers", |s, body| {
                        crate::responses::apply_indexers(s, &body);
                    });
                });
            }
        })
        .build(kit);

    let test_button = Button::new("Test")
        .variant(ButtonVariant::Outline)
        .on_press(|s: &mut State| {
            let name = s.indexer_name.text.trim().to_string();
            let url = s.indexer_url.text.trim().to_string();
            if url.is_empty() {
                s.status = "Enter an indexer URL before testing.".to_string();
            } else {
                let body = serde_json::json!({
                    "name": name,
                    "kind": s.indexer_kind,
                    "url": url,
                    "api_key": s.indexer_key.text.trim(),
                })
                .to_string();
                crate::client::spawn_post_json("indexers/test", body, |s, resp| {
                    s.status = if resp.contains("ok") {
                        "Indexer reachable.".to_string()
                    } else {
                        "Indexer test failed.".to_string()
                    };
                });
            }
        })
        .build(kit);

    let type_row = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            Badge::new("Torznab")
                .variant(BadgeVariant::Accent)
                .build(kit),
        )
        .child(Badge::new("Newznab").build(kit))
        .child(Badge::new("Prowlarr").build(kit))
        .child(
            text("Torznab is used for new indexers.".to_string())
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );

    let form = col()
        .w_full()
        .max_w(560.0)
        .gap(16.0)
        .child(name_field)
        .child(url_field)
        .child(api_key_field)
        .child(row().gap(8.0).child(add_button).child(test_button));

    let mut indexers_card = group(kit, "Add an indexer", "")
        .child(type_row)
        .child(form)
        .child(Divider::horizontal().build(kit))
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(
                    text("Configured indexers".to_string())
                        .font(kit.ty.small_medium)
                        .color(kit.c.text_base),
                )
                .child(Badge::new(state.indexers.len().to_string()).build(kit)),
        );

    if state.indexers.is_empty() {
        indexers_card = indexers_card.child(
            col()
                .w_full()
                .gap(8.0)
                .padding(16.0)
                .radius(kit.radius.sm)
                .fill(kit.c.layer_03)
                .border(1.0, kit.c.border_base)
                .child(
                    text("No indexers configured".to_string())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    text(
                        "Fill in the form above and choose Add indexer. You can test the connection before or after adding it."
                            .to_string(),
                    )
                    .font(kit.ty.caption())
                    .color(kit.c.text_muted)
                    .wrap(),
                ),
        );
    } else {
        let mut list = col().w_full().gap(8.0);
        for (index, raw) in state.indexers.iter().enumerate() {
            list = list.child(indexer_row(raw, index, kit));
        }
        indexers_card = indexers_card.child(list);
    }

    indexers_card
}

fn indexer_row(raw: &str, index: usize, kit: &Kit) -> El {
    let (name, url) = split_indexer(raw);
    let (kind, kind_variant) = indexer_kind(raw, &url);

    let test_name = name.clone();
    let test_url = url.clone();
    let test = Button::new("Test")
        .variant(ButtonVariant::Outline)
        .on_press(move |s: &mut State| {
            if test_url.is_empty() {
                s.status = format!("{} has no URL to test.", test_name);
            } else {
                s.status = format!("Testing {}...", test_name);
            }
        })
        .build(kit);

    let title = if name.is_empty() {
        "Unnamed indexer".to_string()
    } else {
        name
    };

    let mut details = col().gap(2.0).grow(1.0).shrink().min_w(0.0).child(
        text(title)
            .font(kit.ty.body_medium)
            .color(kit.c.text_base)
            .truncate(),
    );
    let url_text = if url.is_empty() {
        "No URL saved".to_string()
    } else {
        url
    };
    details = details.child(
        text(url_text)
            .font(kit.ty.small)
            .color(kit.c.text_muted)
            .truncate(),
    );

    row()
        .w_full()
        .key(format!("indexer-{index}"))
        .gap(12.0)
        .center_y()
        .px(12.0)
        .py(10.0)
        .radius(kit.radius.sm)
        .fill(kit.c.layer_03)
        .border(1.0, kit.c.border_base)
        .child(details)
        .child(Badge::new(kind).variant(kind_variant).build(kit))
        .child(test)
}

/// Entries added here store `name<TAB>url<TAB>api_key`. Older request entries store
/// `name (url)`. Accept both so the list keeps working as the app grows.
fn split_indexer(raw: &str) -> (String, String) {
    let mut parts = raw.splitn(3, '\t');
    let name = parts.next().unwrap_or("").trim().to_string();
    let url = parts.next().unwrap_or("").trim().to_string();
    if !url.is_empty() {
        return (name, url);
    }
    if let (Some(open), Some(close)) = (raw.find(" ("), raw.rfind(')'))
        && close > open
    {
        return (
            raw[..open].trim().to_string(),
            raw[open + 2..close].trim().to_string(),
        );
    }
    (name, url)
}

fn indexer_kind(raw: &str, url: &str) -> (&'static str, BadgeVariant) {
    let haystack = format!("{} {}", raw, url).to_lowercase();
    if haystack.contains("newznab") {
        ("Newznab", BadgeVariant::Neutral)
    } else if haystack.contains("prowlarr") {
        ("Prowlarr", BadgeVariant::Subtle)
    } else {
        ("Torznab", BadgeVariant::Accent)
    }
}
