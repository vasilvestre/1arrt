#![forbid(unsafe_code)]
//! Entry point for the component gallery; the stories live in `ui/src/gallery.rs`.
//!
//! Native: `cargo run --example gallery -p onerarrt-ui`.
//! Web: `scripts/web-build.sh onerarrt-ui --example gallery --out target/gallery-web`.

fn main() {
    onerarrt_ui::gallery::app().run();
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    onerarrt_ui::gallery::app().run();
}
