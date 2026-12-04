use crate::State;
use rune::{Cx, El, col, row, text};
use rune_kit::{Badge, BadgeVariant, Card, Kit, Progress};

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

    let active = state.downloads.len();
    let queued = 0usize;
    let completed = state.downloads.iter().filter(|d| d.progress >= 1.0).count();

    let stats = col().gap(12.0).child(
        row()
            .gap(12.0)
            .child(stat_card(kit, "Active", &active.to_string()))
            .child(stat_card(kit, "Queued", &queued.to_string()))
            .child(stat_card(kit, "Completed", &completed.to_string())),
    );

    let mut root = col().gap(16.0).child(
        text("Downloads".to_string())
            .font(kit.ty.body_medium)
            .color(kit.c.text_base),
    );
    root = root.child(stats);

    if state.downloads.is_empty() {
        return root.child(
            Card::new()
                .description(
                    "No downloads queued. Search and grab a release to start one.".to_string(),
                )
                .build(kit),
        );
    }

    let mut queue = col().gap(8.0);
    for (i, d) in state.downloads.iter().enumerate() {
        let name = d.name.clone();
        let progress = (d.progress * 100.0) as f32;
        let state_label = if d.state.is_empty() {
            "downloading".to_string()
        } else {
            d.state.clone()
        };
        let progress_bar = Progress::new(Some(d.progress as f32))
            .label(format!("{:.0}%", progress))
            .show_value()
            .build(kit);
        let card = Card::new()
            .title(name.clone(), None)
            .description(format!("{}  •  {}", format_size(d.size), state_label))
            .child(row().gap(8.0).child(progress_bar))
            .build(kit)
            .key(format!("download-{}", i));
        queue = queue.child(card);
    }

    root.child(queue)
}

fn stat_card(kit: &Kit, label: &str, value: &str) -> El {
    Card::new()
        .title(value.to_string(), None)
        .description(label.to_string())
        .build(kit)
}

fn format_size(bytes: u64) -> String {
    let gb = bytes as f64 / 1_073_741_824.0;
    if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{:.0} MB", bytes as f64 / 1_048_576.0)
    }
}
