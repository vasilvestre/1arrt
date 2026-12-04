use crate::State;
use rune::{Cx, El, col, el, row, text};
use rune_kit::{Badge, BadgeVariant, Button, ButtonVariant, Kit, Slider};

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = (state, cx);

    let title_bar = row()
        .w_full()
        .justify_between()
        .items_center()
        .px(16.0)
        .py(8.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(
            col()
                .gap(2.0)
                .child(
                    text("The Bear")
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    text("S03E04 - 28 min")
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                ),
        )
        .child(
            row()
                .gap(8.0)
                .child(Badge::new("1080p").variant(BadgeVariant::Accent).build(kit))
                .child(
                    Badge::new("WEB-DL")
                        .variant(BadgeVariant::Subtle)
                        .build(kit),
                ),
        );

    let video = el()
        .w_full()
        .aspect_ratio(16.0 / 9.0)
        .radius(kit.radius.md)
        .fill(kit.c.bg_deep)
        .border(1.0, kit.c.border_muted)
        .center()
        .child(
            col()
                .gap(4.0)
                .items_center()
                .child(
                    text("Video placeholder")
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_muted),
                )
                .child(
                    text("No stream attached")
                        .font(kit.ty.small)
                        .color(kit.c.text_faint),
                ),
        );

    let play = Button::new("Play")
        .variant(ButtonVariant::Submit)
        .on_press(|_: &mut State| {})
        .build(kit);
    let pause = Button::new("Pause")
        .variant(ButtonVariant::Ghost)
        .on_press(|_: &mut State| {})
        .build(kit);
    let stop = Button::new("Stop")
        .variant(ButtonVariant::Ghost)
        .on_press(|_: &mut State| {})
        .build(kit);

    let seek = Slider::new("seek", 0.0)
        .range(0.0..=1.0)
        .width(300.0)
        .label("Seek")
        .hide_label()
        .build(kit);
    let volume = Slider::new("volume", 0.8)
        .range(0.0..=1.0)
        .width(120.0)
        .label("Volume")
        .hide_label()
        .build(kit);

    let fullscreen = Button::new("Fullscreen")
        .variant(ButtonVariant::GhostMuted)
        .on_press(|_: &mut State| {})
        .build(kit);

    let controls = row()
        .w_full()
        .gap(16.0)
        .items_center()
        .px(16.0)
        .py(8.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(play)
        .child(pause)
        .child(stop)
        .child(seek)
        .child(volume)
        .child(fullscreen);

    col()
        .gap(16.0)
        .child(title_bar)
        .child(video)
        .child(controls)
}
