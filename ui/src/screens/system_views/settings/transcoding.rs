//! Which encoder converts videos the browser cannot play as they are.

use super::{ChipAction, chips, group};
use crate::State;
use rune::{El, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

/// `/api/v1/settings/transcode`: the saved choice and what this machine offers.
#[derive(Clone, Debug, Default)]
pub struct TranscodeInfo {
    /// Saved encoder; empty picks automatically.
    pub encoder: String,
    /// The encoder new sessions use.
    pub active: String,
    pub hardware: bool,
    /// Encoders this machine's ffmpeg lists, software last.
    pub options: Vec<String>,
    pub dir: String,
    pub device: TextEdit,
}

pub fn load() {
    crate::client::spawn_get("settings/transcode", |s, body| apply(s, &body));
}

pub fn apply(state: &mut State, body: &str) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return;
    };
    if value["active"].as_str().is_none() {
        state.status = format!("Could not save: {body}");
        return;
    }
    let text = |key: &str| value[key].as_str().unwrap_or_default().to_string();
    state.transcode = TranscodeInfo {
        encoder: text("encoder"),
        active: text("active"),
        hardware: value["hardware"].as_bool().unwrap_or(false),
        options: value["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        dir: text("transcode_dir"),
        device: TextEdit::new(text("vaapi_device")),
    };
}

fn save(state: &mut State, encoder: String) {
    let body = serde_json::json!({
        "encoder": encoder,
        "vaapi_device": state.transcode.device.text.trim(),
    })
    .to_string();
    crate::client::spawn_post_json("settings/transcode", body, |s, resp| {
        s.status.clear();
        apply(s, &resp);
        if s.status.is_empty() {
            s.status = "Saved. Videos started from now on use it.".to_string();
        }
    });
}

fn label(encoder: &str) -> String {
    match encoder {
        "" => "Automatic".to_string(),
        "libx264" => "Software (CPU)".to_string(),
        "h264_vaapi" => "VAAPI (Intel / AMD)".to_string(),
        "h264_qsv" => "Quick Sync (Intel)".to_string(),
        "h264_nvenc" => "NVENC (NVIDIA)".to_string(),
        "h264_videotoolbox" => "VideoToolbox (Apple)".to_string(),
        "h264_amf" => "AMF (AMD)".to_string(),
        other => other.to_string(),
    }
}

pub fn view(state: &State, kit: &Kit) -> El {
    let info = &state.transcode;
    let mut options = vec![String::new()];
    options.extend(info.options.iter().cloned());
    if !options.iter().any(|o| o == "libx264") {
        options.push("libx264".to_string());
    }
    let encoder = chips(
        kit,
        "Encoder",
        options.into_iter().map(|option| {
            let active = info.encoder == option;
            let title = label(&option);
            let action: ChipAction = Box::new(move |s: &mut State| save(s, option.clone()));
            (title, active, action)
        }),
    );
    let running = if info.active.is_empty() {
        "Loading…".to_string()
    } else {
        format!(
            "In use: {}{}",
            label(&info.active),
            if info.hardware {
                ", on the graphics card"
            } else {
                ""
            }
        )
    };
    let mut hardware = group(
        kit,
        "Hardware acceleration",
        "A graphics card converts video faster and with less CPU. Automatic tries each one \
         this machine lists and keeps the first that works.",
    )
    .child(encoder)
    .child(text(running).font(kit.ty.small).color(kit.c.text_muted));
    if info.encoder.is_empty() || info.encoder == "h264_vaapi" {
        let device = TextInput::new(&info.device)
            .on_edit(|s: &mut State| &mut s.transcode.device)
            .label("VAAPI device")
            .placeholder("/dev/dri/renderD128")
            .width(None)
            .build(kit);
        let save_device = Button::new("Save device")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut State| {
                let encoder = s.transcode.encoder.clone();
                save(s, encoder)
            })
            .build(kit);
        hardware = hardware.child(
            row()
                .w_full()
                .gap(8.0)
                .items_end()
                .child(
                    col()
                        .grow(1.0)
                        .child(super::labelled(kit, "VAAPI device", device)),
                )
                .child(save_device),
        );
    }
    col().w_full().gap(16.0).child(hardware).child(
        group(
            kit,
            "Working folder",
            "Converted segments are written here while a video plays. Set ONERARRT_TRANSCODE_DIR to move it.",
        )
        .child(
            text(if info.dir.is_empty() {
                "…".to_string()
            } else {
                info.dir.clone()
            })
            .font(kit.ty.small)
            .color(kit.c.text_base),
        ),
    )
}
