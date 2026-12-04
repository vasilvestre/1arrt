CREATE TABLE IF NOT EXISTS playback_state (
    item_id TEXT PRIMARY KEY,
    position_seconds REAL NOT NULL DEFAULT 0,
    watched INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    FOREIGN KEY (item_id) REFERENCES media_items(id) ON DELETE CASCADE
);