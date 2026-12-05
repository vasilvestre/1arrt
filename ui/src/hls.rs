//! Browser MSE bridge. The JS module parses the HLS playlist and appends complete fMP4
//! segments to a MediaSource; Rune's Player then plays the object URL.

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

    #[wasm_bindgen(js_name = disposeHlsSource)]
    pub fn dispose_hls_source(source_url: &str);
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
pub fn set_hls_playhead(_source_url: &str, _seconds: f64) {}

#[cfg(not(target_arch = "wasm32"))]
pub fn hls_buffered(_source_url: &str) -> f64 {
    0.0
}

#[cfg(not(target_arch = "wasm32"))]
pub fn dispose_hls_source(_source_url: &str) {}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(module = "/src/hls.js")]
extern "C" {
    #[wasm_bindgen(js_name = mountVideo)]
    pub fn mount_video(playlist_url: &str, duration: f64, direct: bool, title: &str) -> bool;

    #[wasm_bindgen(js_name = unmountVideo)]
    pub fn unmount_video();

    #[wasm_bindgen(js_name = setVideoRect)]
    pub fn set_video_rect(x: f32, y: f32, width: f32, height: f32);

    #[wasm_bindgen(js_name = videoPlay)]
    pub fn video_play();

    #[wasm_bindgen(js_name = videoPause)]
    pub fn video_pause();

    #[wasm_bindgen(js_name = videoSeek)]
    pub fn video_seek(seconds: f64);

    #[wasm_bindgen(js_name = videoTime)]
    pub fn video_time() -> f64;

    #[wasm_bindgen(js_name = videoIsPlaying)]
    pub fn video_is_playing() -> bool;

    #[wasm_bindgen(js_name = videoSetVolume)]
    pub fn video_set_volume(value: f64);

    #[wasm_bindgen(js_name = videoSetMuted)]
    pub fn video_set_muted(muted: bool);

    #[wasm_bindgen(js_name = videoSetRate)]
    pub fn video_set_rate(rate: f64);

    #[wasm_bindgen(js_name = videoSetSubtitle)]
    pub fn video_set_subtitle(url: &str);

    #[wasm_bindgen(js_name = videoBuffered)]
    pub fn video_buffered() -> f64;

    #[wasm_bindgen(js_name = videoState)]
    pub fn video_state() -> String;

    #[wasm_bindgen(js_name = videoSourceError)]
    pub fn video_source_error() -> String;

    #[wasm_bindgen(js_name = videoSetPlayhead)]
    pub fn video_set_playhead(seconds: f64);

    #[wasm_bindgen(js_name = videoRequestFullscreen)]
    pub fn video_request_fullscreen();

    #[wasm_bindgen(js_name = videoRequestPictureInPicture)]
    pub fn video_request_picture_in_picture();
}

#[cfg(not(target_arch = "wasm32"))]
pub fn mount_video(_: &str, _: f64, _: bool, _: &str) -> bool {
    false
}
#[cfg(not(target_arch = "wasm32"))]
pub fn unmount_video() {}
#[cfg(not(target_arch = "wasm32"))]
pub fn set_video_rect(_: f32, _: f32, _: f32, _: f32) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_play() {}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_pause() {}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_seek(_: f64) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_time() -> f64 {
    0.0
}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_is_playing() -> bool {
    false
}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_set_volume(_: f64) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_set_muted(_: bool) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_set_rate(_: f64) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_set_subtitle(_: &str) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_buffered() -> f64 {
    0.0
}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_state() -> String {
    "idle".to_string()
}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_source_error() -> String {
    String::new()
}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_set_playhead(_: f64) {}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_request_fullscreen() {}
#[cfg(not(target_arch = "wasm32"))]
pub fn video_request_picture_in_picture() {}
