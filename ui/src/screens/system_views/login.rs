use crate::State;
use rune::{Cx, El, TextStyle, col, el, text};
use rune_kit::{Button, ButtonVariant, Divider, Kit, TextInput};

const BRAND: TextStyle = TextStyle::new(26.0, 650.0).lh(32.0);

pub fn view(state: &State, cx: &mut Cx<State>, kit: &Kit) -> El {
    let _ = cx;

    let username_field = TextInput::new(&state.login_user)
        .on_edit(|s: &mut State| &mut s.login_user)
        .label("Username")
        .placeholder("Username")
        .width(None)
        .build(kit);

    let password_field = TextInput::new(&state.login_pass)
        .on_edit(|s: &mut State| &mut s.login_pass)
        .label("Password")
        .placeholder("Password")
        .secure()
        .width(None)
        .build(kit);

    let server_field = TextInput::new(&state.login_server)
        .on_edit(|s: &mut State| &mut s.login_server)
        .label("Server")
        .placeholder("https://seedbox.example/onerarrt")
        .width(None)
        .build(kit);

    let sign_in = Button::new("Sign in")
        .variant(ButtonVariant::Submit)
        .expanded(true)
        .on_press(|s: &mut State| {
            #[cfg(not(target_arch = "wasm32"))]
            crate::connect(s);
            #[cfg(target_arch = "wasm32")]
            {
                s.status.clear();
                s.screen = crate::Screen::Home;
            }
        })
        .build(kit);

    let error_area = if state.status.is_empty() {
        el().w_full().h(16.0)
    } else {
        text(state.status.clone())
            .font(kit.ty.small)
            .color(kit.c.danger.fg)
            .w_full()
    };

    let brand = col()
        .gap(4.0)
        .items_center()
        .w_full()
        .child(text("onerarrt").font(BRAND).color(kit.c.text_base))
        .child(
            text("Media server")
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );

    let form = col()
        .gap(16.0)
        .w_full()
        .child(brand)
        .child(Divider::horizontal().build(kit))
        .child(server_field)
        .child(username_field)
        .child(password_field)
        .child(error_area)
        .child(sign_in);

    let card = col()
        .w_full()
        .max_w(380.0)
        .padding(24.0)
        .radius(kit.radius.lg)
        .fill(kit.c.layer_01)
        .border(1.0, kit.c.border_muted)
        .child(form);

    col()
        .w_full()
        .items_center()
        .py(48.0)
        .gap(16.0)
        .child(card)
        .child(
            text("onerarrt 0.1")
                .font(kit.ty.small)
                .color(kit.c.text_faint),
        )
}
