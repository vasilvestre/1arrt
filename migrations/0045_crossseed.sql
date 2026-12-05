CREATE TABLE IF NOT EXISTS cross_seeds (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    info_hash TEXT NOT NULL,
    item_id TEXT,
    name TEXT,
    status TEXT NOT NULL DEFAULT 'candidate',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(info_hash, item_id)
);