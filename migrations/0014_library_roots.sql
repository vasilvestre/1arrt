CREATE TABLE IF NOT EXISTS library_roots (
    kind TEXT PRIMARY KEY,
    path TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);