CREATE TABLE IF NOT EXISTS custom_formats (
    name TEXT PRIMARY KEY,
    score INTEGER NOT NULL DEFAULT 0,
    forbidden INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);