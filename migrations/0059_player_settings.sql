-- Per-user player preferences. The web player reads and writes these through
-- /api/v1/player-settings so a setting survives a reload and follows the user.
CREATE TABLE IF NOT EXISTS user_player_settings (
    user_id TEXT PRIMARY KEY,
    quality TEXT NOT NULL DEFAULT 'auto',
    speed TEXT NOT NULL DEFAULT 'balanced',
    resume_behavior TEXT NOT NULL DEFAULT 'ask',
    autoplay_next INTEGER NOT NULL DEFAULT 1,
    volume REAL NOT NULL DEFAULT 0.8,
    auto_hide INTEGER NOT NULL DEFAULT 1,
    audio_language TEXT NOT NULL DEFAULT '',
    subtitle_language TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
