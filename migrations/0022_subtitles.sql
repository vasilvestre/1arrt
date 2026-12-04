CREATE TABLE IF NOT EXISTS subtitles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    item_id TEXT,
    path TEXT NOT NULL UNIQUE,
    language TEXT,
    format TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX IF NOT EXISTS idx_subtitles_path ON subtitles(path);