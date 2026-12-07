//! Torrent lifecycle rules and the client's qBittorrent RSS feeds and rules.

use super::super::{ChipAction, chips, group, labelled};
use crate::{State, components};
use rune::{El, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

const ACTIONS: [&str; 3] = ["pause", "delete", "tag"];

/// Fetch the rule list and, when a client is chosen, its RSS feeds and rules.
pub fn load(state: &State) {
    crate::client::spawn_get("torrent-rules", |s, body| {
        crate::responses::apply_torrent_rules(s, &body);
    });
    let name = state.admin_client.trim().to_string();
    if name.is_empty() {
        return;
    }
    let feeds = format!("download-clients/{name}/rss/feeds");
    crate::client::spawn_get(&feeds, |s, body| {
        crate::responses::apply_rss_feeds(s, &body);
    });
    let rules = format!("download-clients/{name}/rss/rules");
    crate::client::spawn_get(&rules, |s, body| {
        crate::responses::apply_rss_rules(s, &body);
    });
}

pub fn view(state: &State, kit: &Kit) -> El {
    let mut page = col().w_full().gap(16.0).child(lifecycle(state, kit));
    if !state.admin_client.trim().is_empty() {
        page = page.child(rss(state, kit));
    }
    page
}

fn lifecycle(state: &State, kit: &Kit) -> El {
    let mut card = group(
        kit,
        "Lifecycle rules",
        "Pause, delete or tag torrents once they meet a condition.",
    );

    if state.torrent_rules.is_empty() {
        card = card.child(components::empty_state(
            kit,
            "No lifecycle rules",
            "Create a rule below to act on torrents automatically.",
        ));
    } else {
        for (index, rule) in state.torrent_rules.iter().enumerate() {
            card = card.child(rule_row(kit, rule, index));
        }
    }

    if !state.rule_run_summary.trim().is_empty() {
        card = card.child(
            text(format!("Last run: {}", state.rule_run_summary))
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .wrap(),
        );
    }

    card.child(
        text("Create a rule".to_string())
            .font(kit.ty.small_medium)
            .color(kit.c.text_base),
    )
    .child(create_form(state, kit))
}

fn rule_row(kit: &Kit, rule: &crate::TorrentRuleRow, index: usize) -> El {
    let id = rule.id;
    let dry = Button::new("Dry run")
        .variant(ButtonVariant::Outline)
        .on_press(move |_s: &mut State| {
            let path = format!("torrent-rules/{id}/run?dry_run=true");
            crate::client::spawn_post_json(&path, "{}".to_string(), |s, body| {
                crate::responses::apply_rule_run(s, &body);
            });
        })
        .build(kit);
    let run = Button::new("Run")
        .variant(ButtonVariant::Contrast)
        .on_press(move |_s: &mut State| {
            let path = format!("torrent-rules/{id}/run");
            crate::client::spawn_post_json(&path, "{}".to_string(), |s, body| {
                crate::responses::apply_rule_run(s, &body);
                load(s);
            });
        })
        .build(kit);
    let delete = Button::new("Delete")
        .variant(ButtonVariant::GhostMuted)
        .on_press(move |_s: &mut State| {
            let path = format!("torrent-rules/{id}");
            crate::client::spawn_delete(&path, None, |s, _| load(s));
        })
        .build(kit);

    row()
        .w_full()
        .key(format!("rule-{index}"))
        .gap(12.0)
        .center_y()
        .px(12.0)
        .py(10.0)
        .radius(kit.radius.sm)
        .fill(kit.c.layer_03)
        .border(1.0, kit.c.border_base)
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(rule.name.clone())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base)
                        .truncate(),
                )
                .child(
                    text(condition_summary(rule))
                        .font(kit.ty.small)
                        .color(kit.c.text_muted)
                        .truncate(),
                ),
        )
        .child(
            text(action_label(rule))
                .w(120.0)
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .truncate(),
        )
        .child(
            text((if rule.enabled { "Enabled" } else { "Disabled" }).to_string())
                .w(70.0)
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        )
        .child(dry)
        .child(run)
        .child(delete)
}

fn condition_summary(rule: &crate::TorrentRuleRow) -> String {
    let conditions = &rule.conditions;
    let mut parts = Vec::new();
    if let Some(days) = conditions.older_than_days {
        parts.push(format!("older than {days}d"));
    }
    if let Some(days) = conditions.completed_before_days {
        parts.push(format!("completed over {days}d ago"));
    }
    if let Some(hours) = conditions.seeding_time_hours {
        parts.push(format!("seeded {hours}h"));
    }
    if let Some(ratio) = conditions.ratio_at_least {
        parts.push(format!("ratio {ratio:.2}"));
    }
    if parts.is_empty() {
        "no conditions".to_string()
    } else {
        parts.join(", ")
    }
}

fn action_label(rule: &crate::TorrentRuleRow) -> String {
    match (rule.action.as_str(), &rule.action_param) {
        ("tag", Some(param)) => format!("tag: {param}"),
        (action, _) => action.to_string(),
    }
}

fn create_form(state: &State, kit: &Kit) -> El {
    let action_chips = chips(
        kit,
        "Action",
        ACTIONS.iter().map(|action| {
            let value = action.to_string();
            let active = state.rule_action == *action;
            let chosen = value.clone();
            let press: ChipAction = Box::new(move |s: &mut State| s.rule_action = chosen.clone());
            (value, active, press)
        }),
    );

    let create = Button::new("Create rule")
        .variant(ButtonVariant::Submit)
        .on_press(|s: &mut State| {
            let name = s.rule_name.text.trim().to_string();
            if name.is_empty() {
                s.status = "Add a rule name first.".to_string();
                return;
            }
            let mut body = serde_json::Map::new();
            body.insert("name".to_string(), serde_json::json!(name));
            body.insert("action".to_string(), serde_json::json!(s.rule_action));
            body.insert("enabled".to_string(), serde_json::json!(true));
            if s.rule_action == "tag" {
                let tag = s.rule_param.text.trim();
                if tag.is_empty() {
                    s.status = "Add a tag for the tag action.".to_string();
                    return;
                }
                body.insert("action_param".to_string(), serde_json::json!(tag));
            }

            let mut conditions = serde_json::Map::new();
            let older = s.rule_older_than.text.trim();
            if !older.is_empty() {
                let Ok(days) = older.parse::<i64>() else {
                    s.status = "Older than must be a number of days.".to_string();
                    return;
                };
                conditions.insert("older_than_days".to_string(), serde_json::json!(days));
            }
            let completed = s.rule_completed_before.text.trim();
            if !completed.is_empty() {
                let Ok(days) = completed.parse::<i64>() else {
                    s.status = "Completed before must be a number of days.".to_string();
                    return;
                };
                conditions.insert("completed_before_days".to_string(), serde_json::json!(days));
            }
            let seeding = s.rule_seeding_hours.text.trim();
            if !seeding.is_empty() {
                let Ok(hours) = seeding.parse::<i64>() else {
                    s.status = "Seeding time must be a number of hours.".to_string();
                    return;
                };
                conditions.insert("seeding_time_hours".to_string(), serde_json::json!(hours));
            }
            let ratio = s.rule_ratio.text.trim();
            if !ratio.is_empty() {
                let Ok(value) = ratio.parse::<f64>() else {
                    s.status = "Ratio must be a number.".to_string();
                    return;
                };
                conditions.insert("ratio_at_least".to_string(), serde_json::json!(value));
            }
            if conditions.is_empty() {
                s.status = "Set at least one condition.".to_string();
                return;
            }
            body.insert(
                "conditions".to_string(),
                serde_json::Value::Object(conditions),
            );

            let client = s.admin_client.trim();
            body.insert(
                "download_client".to_string(),
                if client.is_empty() {
                    serde_json::Value::Null
                } else {
                    serde_json::json!(client)
                },
            );

            let payload = serde_json::Value::Object(body).to_string();
            crate::client::spawn_post_json("torrent-rules", payload, |s, resp| {
                s.status = if resp.contains("\"error\"") {
                    format!("Could not create rule: {resp}")
                } else {
                    "Rule created.".to_string()
                };
                crate::client::spawn_get("torrent-rules", |s, body| {
                    crate::responses::apply_torrent_rules(s, &body);
                });
            });
        })
        .build(kit);

    col()
        .w_full()
        .max_w(560.0)
        .gap(12.0)
        .child(input(
            kit,
            &state.rule_name,
            |s| &mut s.rule_name,
            "Name",
            "Delete old finished torrents",
        ))
        .child(action_chips)
        .child(input(
            kit,
            &state.rule_param,
            |s| &mut s.rule_param,
            "Tag (only used by the tag action)",
            "onerrart-done",
        ))
        .child(client_chips(state, kit))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(input(
                    kit,
                    &state.rule_older_than,
                    |s| &mut s.rule_older_than,
                    "Older than (days)",
                    "30",
                ))
                .child(input(
                    kit,
                    &state.rule_completed_before,
                    |s| &mut s.rule_completed_before,
                    "Completed before (days)",
                    "7",
                )),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(input(
                    kit,
                    &state.rule_seeding_hours,
                    |s| &mut s.rule_seeding_hours,
                    "Seeding time (hours)",
                    "72",
                ))
                .child(input(
                    kit,
                    &state.rule_ratio,
                    |s| &mut s.rule_ratio,
                    "Ratio at least",
                    "1.0",
                )),
        )
        .child(create)
}

fn client_chips(state: &State, kit: &Kit) -> El {
    let mut items: Vec<(String, bool, ChipAction)> = Vec::new();
    items.push((
        "Any client".to_string(),
        state.admin_client.trim().is_empty(),
        Box::new(|s: &mut State| s.admin_client.clear()),
    ));
    for name in &state.download_clients {
        let value = name.clone();
        let active = state.admin_client == *name;
        let press: ChipAction = Box::new(move |s: &mut State| s.admin_client = value.clone());
        items.push((name.clone(), active, press));
    }
    chips(kit, "Download client", items)
}

fn rss(state: &State, kit: &Kit) -> El {
    let client = state.admin_client.trim().to_string();
    let mut card = group(
        kit,
        "qBittorrent RSS",
        "Feeds and download rules the chosen client fetches.",
    );

    card = card.child(
        text("Feeds".to_string())
            .font(kit.ty.small_medium)
            .color(kit.c.text_base),
    );
    if state.rss_feeds.is_empty() {
        card = card.child(components::empty_state(
            kit,
            "No RSS feeds",
            "Add a feed URL below.",
        ));
    } else {
        for (index, feed) in state.rss_feeds.iter().enumerate() {
            card = card.child(feed_row(kit, feed, &client, index));
        }
    }

    card = card
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(input(
                    kit,
                    &state.rss_feed_url,
                    |s| &mut s.rss_feed_url,
                    "Feed URL",
                    "https://tracker.example/rss",
                ))
                .child(input(
                    kit,
                    &state.rss_feed_path,
                    |s| &mut s.rss_feed_path,
                    "Path (optional)",
                    "tracker",
                )),
        )
        .child(add_feed_button(&client, kit));

    card = card.child(
        text("Rules".to_string())
            .font(kit.ty.small_medium)
            .color(kit.c.text_base),
    );
    if state.rss_rules.is_empty() {
        card = card.child(components::empty_state(
            kit,
            "No RSS rules",
            "Add a rule name below.",
        ));
    } else {
        for (index, rule) in state.rss_rules.iter().enumerate() {
            card = card.child(rss_rule_row(kit, rule, &client, index));
        }
    }

    card.child(
        row()
            .w_full()
            .gap(8.0)
            .child(input(
                kit,
                &state.rss_rule_name,
                |s| &mut s.rss_rule_name,
                "Rule name",
                "Match every feed",
            ))
            .child(add_rule_button(&client, kit)),
    )
}

fn feed_row(kit: &Kit, feed: &crate::RssFeedRow, client: &str, index: usize) -> El {
    let path = feed.path.clone();
    let client = client.to_string();
    let delete = Button::new("Delete")
        .variant(ButtonVariant::GhostMuted)
        .on_press(move |_s: &mut State| {
            let endpoint = format!("download-clients/{client}/rss/feeds");
            let body = serde_json::json!({ "path": path }).to_string();
            crate::client::spawn_delete(&endpoint, Some(body), |s, _| load(s));
        })
        .build(kit);

    let title = feed.title.clone().unwrap_or_else(|| feed.path.clone());
    let detail = feed.url.clone().unwrap_or_else(|| feed.path.clone());

    row()
        .w_full()
        .key(format!("feed-{index}"))
        .gap(12.0)
        .center_y()
        .px(12.0)
        .py(10.0)
        .radius(kit.radius.sm)
        .fill(kit.c.layer_03)
        .border(1.0, kit.c.border_base)
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(title)
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base)
                        .truncate(),
                )
                .child(
                    text(detail)
                        .font(kit.ty.small)
                        .color(kit.c.text_muted)
                        .truncate(),
                ),
        )
        .child(delete)
}

fn add_feed_button(client: &str, kit: &Kit) -> El {
    let endpoint = format!("download-clients/{client}/rss/feeds");
    Button::new("Add feed")
        .variant(ButtonVariant::Submit)
        .on_press(move |s: &mut State| {
            let url = s.rss_feed_url.text.trim().to_string();
            if url.is_empty() {
                s.status = "Add a feed URL first.".to_string();
                return;
            }
            let mut body = serde_json::Map::new();
            body.insert("url".to_string(), serde_json::json!(url));
            let path = s.rss_feed_path.text.trim();
            if !path.is_empty() {
                body.insert("path".to_string(), serde_json::json!(path));
            }
            let payload = serde_json::Value::Object(body).to_string();
            let endpoint = endpoint.clone();
            crate::client::spawn_post_json(&endpoint, payload, |s, _| load(s));
        })
        .build(kit)
}

fn rss_rule_row(kit: &Kit, rule: &crate::RssRuleRow, client: &str, index: usize) -> El {
    let name = rule.name.clone();
    let client = client.to_string();
    let delete = Button::new("Delete")
        .variant(ButtonVariant::GhostMuted)
        .on_press(move |_s: &mut State| {
            let endpoint = format!("download-clients/{client}/rss/rules");
            let body = serde_json::json!({ "name": name }).to_string();
            crate::client::spawn_delete(&endpoint, Some(body), |s, _| load(s));
        })
        .build(kit);

    row()
        .w_full()
        .key(format!("rss-rule-{index}"))
        .gap(12.0)
        .center_y()
        .px(12.0)
        .py(10.0)
        .radius(kit.radius.sm)
        .fill(kit.c.layer_03)
        .border(1.0, kit.c.border_base)
        .child(
            text(rule.name.clone())
                .grow(1.0)
                .min_w(0.0)
                .font(kit.ty.body_medium)
                .color(kit.c.text_base)
                .truncate(),
        )
        .child(delete)
}

fn add_rule_button(client: &str, kit: &Kit) -> El {
    let endpoint = format!("download-clients/{client}/rss/rules");
    Button::new("Add rule")
        .variant(ButtonVariant::Submit)
        .on_press(move |s: &mut State| {
            let name = s.rss_rule_name.text.trim().to_string();
            if name.is_empty() {
                s.status = "Add a rule name first.".to_string();
                return;
            }
            let payload = serde_json::json!({
                "name": name,
                "rule": { "mustContain": "" },
            })
            .to_string();
            let endpoint = endpoint.clone();
            crate::client::spawn_post_json(&endpoint, payload, |s, _| load(s));
        })
        .build(kit)
}

fn input(
    kit: &Kit,
    edit: &TextEdit,
    lens: fn(&mut State) -> &mut TextEdit,
    label: &str,
    placeholder: &str,
) -> El {
    labelled(
        kit,
        label,
        TextInput::new(edit)
            .on_edit(lens)
            .label(label)
            .placeholder(placeholder)
            .width(None)
            .build(kit),
    )
}
