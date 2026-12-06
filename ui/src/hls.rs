//! Browser bridge for the player. The JS module parses the HLS playlist and appends complete
//! fMP4 segments to a MediaSource; Rune's Player then plays the object URL. It also covers
//! what the Player leaves to the app on the web: subtitle cues, Picture-in-Picture and
//! Media Session.

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/src/hls.js")]
extern "C" {
    #[wasm_bindgen(js_name = clientCapabilities)]
    pub fn client_capabilities() -> String;

    #[wasm_bindgen(js_name = createHlsSource)]
    pub fn create_hls_source(playlist_url: &str, duration: f64) -> String;

    #[wasm_bindgen(js_name = setHlsPlayhead)]
    pub fn set_hls_playhead(source_url: &str, seconds: f64);

    #[wasm_bindgen(js_name = hlsBuffered)]
    pub fn hls_buffered(source_url: &str) -> f64;

    #[wasm_bindgen(js_name = hlsSourceError)]
    pub fn hls_source_error(source_url: &str) -> String;

    #[wasm_bindgen(js_name = disposeHlsSource)]
    pub fn dispose_hls_source(source_url: &str);

    /// Fetch a WebVTT file for [`subtitle_at`]; an empty URL clears it.
    #[wasm_bindgen(js_name = loadSubtitles)]
    pub fn load_subtitles(url: &str);

    /// Cue text showing at `seconds` of movie time, empty when none.
    #[wasm_bindgen(js_name = subtitleAt)]
    pub fn subtitle_at(seconds: f64) -> String;

    #[wasm_bindgen(js_name = requestPictureInPicture)]
    fn request_pip_on(element: &wasm_bindgen::JsValue);

    #[wasm_bindgen(js_name = exposeVideo)]
    fn expose_video(element: &wasm_bindgen::JsValue);

    #[wasm_bindgen(js_name = setMediaSession)]
    pub fn set_media_session(title: &str);

    /// `play`, `pause`, `skip:<seconds>`, `seek:<seconds>` or empty.
    #[wasm_bindgen(js_name = takeMediaAction)]
    pub fn take_media_action() -> String;
}

#[cfg(target_arch = "wasm32")]
pub fn request_picture_in_picture(player: &rune::Player) {
    if let Some(element) = player.js_element() {
        request_pip_on(&element);
    }
}

/// Publish the player's element as `window.__onerarrtVideo` for tests and devtools.
#[cfg(target_arch = "wasm32")]
pub fn expose_player(player: &rune::Player) {
    if let Some(element) = player.js_element() {
        expose_video(&element);
    }
}

/// Native builds have no MediaSource; use the playlist URL directly.
#[cfg(not(target_arch = "wasm32"))]
pub fn client_capabilities() -> String {
    r#"{"mp4":true,"h264":true,"aac":true,"hdr":false}"#.to_string()
}
#[cfg(not(target_arch = "wasm32"))]
pub fn create_hls_source(playlist_url: &str, _duration: f64) -> String {
    playlist_url.to_string()
}
#[cfg(not(target_arch = "wasm32"))]
pub fn set_hls_playhead(_: &str, _: f64) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn hls_buffered(_: &str) -> f64 {
    0.0
}
#[cfg(not(target_arch = "wasm32"))]
pub fn hls_source_error(_: &str) -> String {
    String::new()
}
#[cfg(not(target_arch = "wasm32"))]
pub fn dispose_hls_source(_: &str) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn load_subtitles(_: &str) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn subtitle_at(_: f64) -> String {
    String::new()
}
#[cfg(not(target_arch = "wasm32"))]
pub fn request_picture_in_picture(_: &rune::Player) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn expose_player(_: &rune::Player) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn set_media_session(_: &str) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn take_media_action() -> String {
    String::new()
}
