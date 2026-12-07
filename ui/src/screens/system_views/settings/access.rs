//! Which addresses the server listens on and who may connect.

use super::{ChipAction, chips, group, labelled};
use crate::State;
use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

pub fn view(state: &State, kit: &Kit) -> El {
    let field = |edit: &crate::TextEdit,
                 label: &str,
                 hint: &str,
                 on: fn(&mut State) -> &mut crate::TextEdit| {
        labelled(
            kit,
            label,
            TextInput::new(edit)
                .on_edit(on)
                .label(label)
                .placeholder(hint)
                .width(None)
                .build(kit),
        )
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
    let pass = labelled(
        kit,
        "Basic auth password (empty = keep current)",
        TextInput::new(&state.access_pass)
            .on_edit(|s: &mut State| &mut s.access_pass)
            .label("Basic auth password (empty = keep current)")
            .placeholder("password")
            .secure()
            .width(None)
            .build(kit),
    );
    let base_url = field(
        &state.access_base_url,
        "Base URL (reverse-proxy sub-path, e.g. /onerarrt)",
        "/onerarrt",
        |s| &mut s.access_base_url,
    );
    let remote_toggle = chips(
        kit,
        "Remote access (informational; does not itself open or close a port)",
        [true, false].map(|value| {
            let action: ChipAction = Box::new(move |s: &mut State| {
                s.access_remote_enabled = value;
            });
            (
                (if value { "Enabled" } else { "Disabled" }).to_string(),
                state.access_remote_enabled == value,
                action,
            )
        }),
    );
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
                "base_url": s.access_base_url.text.trim(),
                "enable_remote_access": s.access_remote_enabled,
            })
            .to_string();
            crate::client::spawn_post_json("settings/access", body, |s, resp| {
                if resp.contains("\"listen\"") {
                    crate::responses::apply_access(s, &resp);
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
            crate::client::spawn_post_json("settings/access/reset", "{}".to_string(), |s, resp| {
                crate::responses::apply_access(s, &resp);
                s.status = "Remote access reset.".to_string();
            });
        })
        .build(kit);
    let listening = group(
        kit,
        "Listening and access",
        "Applied at once. Connections from this machine are never blocked, so a mistake can \
         always be fixed from here.",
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
    );
    let remote = group(
        kit,
        "Remote access",
        "Base URL needs a restart to take effect. The enabled/disabled flag only tells the \
         UI and remote clients what you believe is true; it does not open or close anything \
         itself, so set it to match whatever actually exposes `listen` beyond this machine \
         (a router port-forward, a reverse proxy, a tunnel).",
    )
    .child(col().gap(8.0).child(base_url).child(remote_toggle));
    col()
        .w_full()
        .gap(20.0)
        .child(listening)
        .child(remote)
        .child(row().gap(8.0).child(save).child(reset))
}
