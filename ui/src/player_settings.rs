/// Per-user player preferences.
#[derive(Clone)]
pub struct PlayerSettings {
    pub quality: String,
    pub speed: String,
    pub resume_behavior: String,
    pub autoplay_next: bool,
    pub volume: f64,
    pub auto_hide: bool,
    pub audio_language: String,
    pub subtitle_language: String,
    /// Language library titles show in. Empty keeps the stored title.
    pub metadata_language: String,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            quality: "auto".to_string(),
            speed: "balanced".to_string(),
            resume_behavior: "ask".to_string(),
            autoplay_next: true,
            volume: 0.8,
            auto_hide: true,
            audio_language: String::new(),
            subtitle_language: String::new(),
            metadata_language: String::new(),
        }
    }
}
