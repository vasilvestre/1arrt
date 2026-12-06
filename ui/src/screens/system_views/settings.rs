use crate::State;
use crate::i18n::Lang;
use rune::{Cx, El, TextStyle, col, el, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Divider, Field, Kit, TextInput};

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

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
                        crate::apply_indexers(s, &body);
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

    let mut indexers_card = section(
        kit,
        "Indexers",
        "Connect the trackers Onerarrt searches for releases. Torznab, Newznab, and Prowlarr all work.",
    )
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

    let status_empty = state.status.trim().is_empty();
    let status_text = if status_empty {
        "No actions yet. Add or test an indexer to see results here."
    } else {
        state.status.as_str()
    };
    let activity_card = section(kit, "Activity", "The latest indexer action.").child(
        row()
            .w_full()
            .gap(10.0)
            .center_y()
            .padding(12.0)
            .radius(kit.radius.sm)
            .fill(kit.c.layer_03)
            .border(1.0, kit.c.border_base)
            .child(el().size(8.0, 8.0).radius(4.0).fill(if status_empty {
                kit.c.text_faint
            } else {
                kit.c.info.fg
            }))
            .child(
                text(status_text.to_string())
                    .font(kit.ty.body)
                    .color(if status_empty {
                        kit.c.text_muted
                    } else {
                        kit.c.text_base
                    })
                    .wrap(),
            ),
    );

    let page_title = TextStyle {
        size: 20.0,
        line_height: 26.0,
        ..kit.ty.body_medium
    };

    col()
        .gap(16.0)
        .max_w(920.0)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text("Settings".to_string())
                        .font(page_title)
                        .color(kit.c.text_base),
                )
                .child(
                    text(
                        "Configure the services Onerarrt uses to search and download releases."
                            .to_string(),
                    )
                    .font(kit.ty.body)
                    .color(kit.c.text_muted),
                ),
        )
        .child(crate::components::if_cap(state.caps.arr, indexers_card))
        .child({
            let scan = Button::new("Scan library")
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut State| {
                    crate::client::spawn_post_json("scan", "{}".to_string(), |s, resp| {
                        s.status = format!("scan: {resp}");
                        crate::client::spawn_get("items?limit=500", |s, body| {
                            crate::apply_items(s, &body);
                        });
                        crate::client::spawn_get("items/latest", |s, body| {
                            crate::apply_latest(s, &body);
                        });
                    });
                })
                .build(kit);
            section(
                kit,
                "Library",
                "Scan configured roots and refresh the catalog.",
            )
            .child(row().gap(8.0).child(scan))
        })
        .child({
            let movies_field = TextInput::new(&state.root_movies)
                .on_edit(|s: &mut State| &mut s.root_movies)
                .label("Movies")
                .placeholder("/media/movies")
                .width(None)
                .build(kit);
            let tv_field = TextInput::new(&state.root_tv)
                .on_edit(|s: &mut State| &mut s.root_tv)
                .label("TV / Series")
                .placeholder("/media/tv")
                .width(None)
                .build(kit);
            let anime_field = TextInput::new(&state.root_anime)
                .on_edit(|s: &mut State| &mut s.root_anime)
                .label("Anime")
                .placeholder("/media/anime")
                .width(None)
                .build(kit);
            let music_field = TextInput::new(&state.root_music)
                .on_edit(|s: &mut State| &mut s.root_music)
                .label("Music")
                .placeholder("/media/music")
                .width(None)
                .build(kit);
            let trash_field = TextInput::new(&state.root_trash)
                .on_edit(|s: &mut State| &mut s.root_trash)
                .label("Trash")
                .placeholder("/media/.trash")
                .width(None)
                .build(kit);
            let save = Button::new("Save roots")
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut State| {
                    let body = serde_json::json!({
                        "movies": s.root_movies.text.trim(),
                        "tv": s.root_tv.text.trim(),
                        "anime": s.root_anime.text.trim(),
                        "music": s.root_music.text.trim(),
                        "trash": s.root_trash.text.trim(),
                    })
                    .to_string();
                    crate::client::spawn_post_json("roots", body, |s, resp| {
                        s.status = format!("roots: {resp}");
                    });
                })
                .build(kit);
            section(kit, "Library roots", "Paths scanned for each media type.")
                .child(
                    col()
                        .gap(8.0)
                        .child(movies_field)
                        .child(tv_field)
                        .child(anime_field)
                        .child(music_field)
                        .child(trash_field),
                )
                .child(row().gap(8.0).child(save))
                .child({
                    let mut lines = col().gap(2.0);
                    if state.free_space.is_empty() {
                        lines = lines.child(
                            text("Free space unavailable".to_string())
                                .font(kit.ty.small)
                                .color(kit.c.text_muted),
                        );
                    } else {
                        for line in &state.free_space {
                            lines = lines.child(
                                text(line.clone())
                                    .font(kit.ty.small)
                                    .color(kit.c.text_muted),
                            );
                        }
                    }
                    lines
                })
        })
        .child(crate::components::if_cap(state.caps.arr, {
            let dir_field = TextInput::new(&state.completed_dir)
                .on_edit(|s: &mut State| &mut s.completed_dir)
                .label("Completed downloads folder")
                .placeholder("/path/to/completed/downloads")
                .width(None)
                .build(kit);
            let save_dir = Button::new("Save folder")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut State| {
                    let body = serde_json::json!(s.completed_dir.text.trim()).to_string();
                    crate::client::spawn_post_json(
                        "settings/completed-downloads",
                        body,
                        |s, resp| {
                            s.status = format!("folder: {resp}");
                        },
                    );
                })
                .build(kit);
            let scan = Button::new("Scan completed downloads")
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut State| {
                    crate::client::spawn_post_json("import/scan", "{}".to_string(), |s, resp| {
                        s.status = format!("import: {resp}");
                    });
                })
                .build(kit);
            section(kit, "Import", "Where finished downloads are imported from.")
                .child(col().gap(8.0).child(dir_field))
                .child(row().gap(8.0).child(save_dir).child(scan))
        }))
        .child(crate::components::if_cap(state.caps.arr, {
            let url_field = TextInput::new(&state.qbit_url)
                .on_edit(|s: &mut State| &mut s.qbit_url)
                .label("URL")
                .placeholder("http://127.0.0.1:8080")
                .width(None)
                .build(kit);
            let user_field = TextInput::new(&state.qbit_user)
                .on_edit(|s: &mut State| &mut s.qbit_user)
                .label("Username")
                .placeholder("admin")
                .width(None)
                .build(kit);
            let pass_field = TextInput::new(&state.qbit_pass)
                .on_edit(|s: &mut State| &mut s.qbit_pass)
                .label("Password")
                .placeholder("password")
                .secure()
                .width(None)
                .build(kit);
            let savepath_field = TextInput::new(&state.qbit_savepath)
                .on_edit(|s: &mut State| &mut s.qbit_savepath)
                .label("Save path (on qBittorrent host)")
                .placeholder("/downloads/movies")
                .width(None)
                .build(kit);
            let category_field = TextInput::new(&state.qbit_category)
                .on_edit(|s: &mut State| &mut s.qbit_category)
                .label("Category")
                .placeholder("movies")
                .width(None)
                .build(kit);
            let add = Button::new("Save client")
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut State| {
                    let body = serde_json::json!({
                        "name": "qBittorrent",
                        "kind": "qbittorrent",
                        "url": s.qbit_url.text.trim(),
                        "username": s.qbit_user.text.trim(),
                        "password": s.qbit_pass.text.trim(),
                        "save_path": s.qbit_savepath.text.trim(),
                        "category": s.qbit_category.text.trim(),
                    })
                    .to_string();
                    crate::client::spawn_post_json("download-clients", body, |s, resp| {
                        s.status = if resp.contains("\"ok\"") {
                            "Download client saved.".to_string()
                        } else {
                            format!("Save failed: {resp}")
                        };
                    });
                })
                .build(kit);
            let test = Button::new("Test")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut State| {
                    let body = serde_json::json!({
                        "name": "qBittorrent",
                        "kind": "qbittorrent",
                        "url": s.qbit_url.text.trim(),
                        "username": s.qbit_user.text.trim(),
                        "password": s.qbit_pass.text.trim(),
                        "save_path": s.qbit_savepath.text.trim(),
                        "category": s.qbit_category.text.trim(),
                    })
                    .to_string();
                    crate::client::spawn_post_json("download-clients/test", body, |s, resp| {
                        s.status = if resp.contains("\"ok\"") {
                            "Download client reachable.".to_string()
                        } else {
                            format!("Test failed: {resp}")
                        };
                    });
                })
                .build(kit);
            section(
                kit,
                "Download client (qBittorrent)",
                "Where grabs are sent.",
            )
            .child(
                col()
                    .gap(8.0)
                    .child(url_field)
                    .child(user_field)
                    .child(pass_field),
            )
            .child(row().gap(8.0).child(add).child(test))
        }))
        .child({
            let field = |edit: &crate::TextEdit,
                         label: &str,
                         hint: &str,
                         on: fn(&mut State) -> &mut crate::TextEdit| {
                TextInput::new(edit)
                    .on_edit(on)
                    .label(label)
                    .placeholder(hint)
                    .width(None)
                    .build(kit)
            };
            let listen = field(
                &state.access_listen,
                "Listen on (comma separated)",
                "127.0.0.1:8096, 192.168.1.10:8096",
                |s| &mut s.access_listen,
            );
            let allow = field(
                &state.access_allow,
                "Allowed IPs / CIDRs (empty = no filter)",
                "192.168.1.0/24, 100.64.0.0/10",
                |s| &mut s.access_allow,
            );
            let proxies = field(
                &state.access_proxies,
                "Trusted reverse proxies (loopback is always trusted)",
                "172.18.0.2",
                |s| &mut s.access_proxies,
            );
            let user = field(
                &state.access_user,
                "Basic auth user (empty = off)",
                "username",
                |s| &mut s.access_user,
            );
            let pass = TextInput::new(&state.access_pass)
                .on_edit(|s: &mut State| &mut s.access_pass)
                .label("Basic auth password (empty = keep current)")
                .placeholder("password")
                .secure()
                .width(None)
                .build(kit);
            let save = Button::new("Save and apply")
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut State| {
                    let split = |t: &str| -> Vec<String> {
                        t.split(',')
                            .map(|x| x.trim().to_string())
                            .filter(|x| !x.is_empty())
                            .collect()
                    };
                    let body = serde_json::json!({
                        "listen": split(&s.access_listen.text),
                        "allow_ips": split(&s.access_allow.text),
                        "trusted_proxies": split(&s.access_proxies.text),
                        "basic_user": s.access_user.text.trim(),
                        "basic_password": s.access_pass.text,
                    })
                    .to_string();
                    crate::client::spawn_post_json("settings/access", body, |s, resp| {
                        if resp.contains("\"listen\"") {
                            crate::apply_access(s, &resp);
                            s.status = "Remote access saved.".to_string();
                        } else {
                            s.status = format!("Remote access rejected: {resp}");
                        }
                    });
                })
                .build(kit);
            let reset = Button::new("Reset to config file")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut State| {
                    crate::client::spawn_post_json(
                        "settings/access/reset",
                        "{}".to_string(),
                        |s, resp| {
                            crate::apply_access(s, &resp);
                            s.status = "Remote access reset.".to_string();
                        },
                    );
                })
                .build(kit);
            section(
                kit,
                "Remote access",
                "Which addresses to listen on and who may connect. Applied immediately. \
                 Connections from this machine are never blocked, so you can always fix a mistake locally.",
            )
            .child(
                col()
                    .gap(8.0)
                    .child(listen)
                    .child(allow)
                    .child(proxies)
                    .child(user)
                    .child(pass),
            )
            .child(
                text(state.access_info.clone())
                    .font(kit.ty.caption())
                    .color(kit.c.text_muted)
                    .wrap(),
            )
            .child(row().gap(8.0).child(save).child(reset))
        })
        .child({
            let name_field = TextInput::new(&state.notif_name)
                .on_edit(|s: &mut State| &mut s.notif_name)
                .label("Name")
                .placeholder("Discord webhook")
                .width(None)
                .build(kit);
            let url_field = TextInput::new(&state.notif_url)
                .on_edit(|s: &mut State| &mut s.notif_url)
                .label("Webhook URL")
                .placeholder("https://example.com/hook")
                .width(None)
                .build(kit);
            let events_field = TextInput::new(&state.notif_events)
                .on_edit(|s: &mut State| &mut s.notif_events)
                .label("Events (comma)")
                .placeholder("grab,import,failure")
                .width(None)
                .build(kit);
            let add = Button::new("Add webhook")
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut State| {
                    let events: Vec<String> = s
                        .notif_events
                        .text
                        .split(',')
                        .map(|x| x.trim().to_string())
                        .filter(|x| !x.is_empty())
                        .collect();
                    let body = serde_json::json!({
                        "name": s.notif_name.text.trim(),
                        "url": s.notif_url.text.trim(),
                        "events": events,
                    })
                    .to_string();
                    crate::client::spawn_post_json("notifications", body, |s, resp| {
                        s.status = format!("notification: {resp}");
                    });
                })
                .build(kit);
            section(
                kit,
                "Notifications",
                "Outbound webhooks for grab/import/failure events.",
            )
            .child(
                col()
                    .gap(8.0)
                    .child(name_field)
                    .child(url_field)
                    .child(events_field),
            )
            .child(row().gap(8.0).child(add))
        })
        .child({
            let (allocator, workers) = state
                .performance
                .clone()
                .unwrap_or_else(|| ("unknown".to_string(), 0));
            section(
                kit,
                "Performance",
                "Chosen at build time. Build with --features jemalloc to cut allocator lock contention.",
            )
            .child(
                row()
                    .gap(8.0)
                    .child(Badge::new(format!("allocator: {allocator}")).build(kit))
                    .child(Badge::new(format!("workers: {workers}")).build(kit)),
            )
        })
        .child({
            let en = Button::new("English")
                .variant(if state.lang == Lang::En {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Outline
                })
                .on_press(|s: &mut State| s.lang = Lang::En)
                .build(kit);
            let fr = Button::new("Français")
                .variant(if state.lang == Lang::Fr {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Outline
                })
                .on_press(|s: &mut State| s.lang = Lang::Fr)
                .build(kit);
            let es = Button::new("Español")
                .variant(if state.lang == Lang::Es {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Outline
                })
                .on_press(|s: &mut State| s.lang = Lang::Es)
                .build(kit);
            let de = Button::new("Deutsch")
                .variant(if state.lang == Lang::De {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Outline
                })
                .on_press(|s: &mut State| s.lang = Lang::De)
                .build(kit);
            section(kit, "Language", "Interface language.")
                .child(row().gap(8.0).child(en).child(fr).child(es).child(de))
        })
        .child(crate::components::if_cap(state.caps.arr, activity_card))
}

fn section(kit: &Kit, title: &str, description: &str) -> El {
    col()
        .w_full()
        .gap(16.0)
        .padding(20.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_02)
        .border(1.0, kit.c.border_base)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text(title.to_string())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    text(description.to_string())
                        .font(kit.ty.caption())
                        .color(kit.c.text_muted)
                        .wrap(),
                ),
        )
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
