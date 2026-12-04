//! Native entry point for `rune dev` and `cargo run -p onerarrt-ui`.
//!
//! The wasm build uses `start` as its entry point, so both targets share one app setup.

fn main() {
    prefer_x11_on_wsl();
    onerarrt_ui::start();
}

#[cfg(not(target_os = "linux"))]
fn prefer_x11_on_wsl() {}

/// WSLg's Weston 9 crashes in its pixman renderer when a client grows the shared
/// memory pool behind client-side decorations (sctk-adwaita does this on window
/// activation and resize). WSLg also runs Xwayland, which draws no client-side
/// decorations. Set `ONERARRT_WAYLAND=1` to keep the Wayland backend.
#[cfg(target_os = "linux")]
fn prefer_x11_on_wsl() {
    let on_wsl = std::env::var_os("WSL_DISTRO_NAME").is_some();
    if !on_wsl
        || std::env::var_os("DISPLAY").is_none()
        || std::env::var_os("ONERARRT_WAYLAND").is_some()
    {
        return;
    }
    // SAFETY: this runs before the windowing backend starts any threads.
    unsafe {
        std::env::remove_var("WAYLAND_DISPLAY");
        std::env::remove_var("WAYLAND_SOCKET");
    }
}
