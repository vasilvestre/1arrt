//! Browser MSE bridge. The JS module parses the HLS playlist and appends complete fMP4
//! segments to a MediaSource; Rune's Player then plays the object URL.

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/src/hls.js")]
extern "C" {
    #[wasm_bindgen(js_name = createHlsSource)]
    pub fn create_hls_source(playlist_url: &str, duration: f64) -> String;

    #[wasm_bindgen(js_name = setHlsPlayhead)]
    pub fn set_hls_playhead(source_url: &str, seconds: f64);

    #[wasm_bindgen(js_name = hlsBuffered)]
    pub fn hls_buffered(source_url: &str) -> f64;

    #[wasm_bindgen(js_name = disposeHlsSource)]
    pub fn dispose_hls_source(source_url: &str);
}

/// Native builds have no MediaSource; use the playlist URL directly.
#[cfg(not(target_arch = "wasm32"))]
pub fn create_hls_source(playlist_url: &str, _duration: f64) -> String {
    playlist_url.to_string()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn set_hls_playhead(_source_url: &str, _seconds: f64) {}

#[cfg(not(target_arch = "wasm32"))]
pub fn hls_buffered(_source_url: &str) -> f64 {
    0.0
}

#[cfg(not(target_arch = "wasm32"))]
pub fn dispose_hls_source(_source_url: &str) {}
