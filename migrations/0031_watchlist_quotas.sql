CREATE TABLE IF NOT EXISTS request_quotas (
    user_id TEXT PRIMARY KEY,
    limit_per_period INTEGER NOT NULL DEFAULT 10,
    period_days INTEGER NOT NULL DEFAULT 7,
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS watchlist (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id TEXT NOT NULL,
    title TEXT NOT NULL,
    year INTEGER,
    kind TEXT NOT NULL DEFAULT 'movie',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE(user_id, title)
);