CREATE TABLE IF NOT EXISTS rss_sync_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    interval_minutes INTEGER NOT NULL DEFAULT 15,
    last_run TEXT,
    last_count INTEGER NOT NULL DEFAULT 0,
    last_error TEXT
);

INSERT OR IGNORE INTO rss_sync_state (id) VALUES (1);

CREATE TABLE IF NOT EXISTS rss_releases (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    indexer TEXT,
    download_url TEXT,
    size INTEGER NOT NULL DEFAULT 0,
    seen_at TEXT NOT NULL DEFAULT (datetime('now'))
);