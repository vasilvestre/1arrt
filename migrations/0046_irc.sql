CREATE TABLE IF NOT EXISTS irc_networks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    host TEXT NOT NULL,
    port INTEGER NOT NULL DEFAULT 6697,
    nick TEXT NOT NULL,
    channels TEXT NOT NULL DEFAULT '[]',
    enabled INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS irc_announces (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    network TEXT,
    channel TEXT,
    title TEXT NOT NULL,
    size INTEGER NOT NULL DEFAULT 0,
    url TEXT,
    info_hash TEXT,
    matched_filter TEXT,
    status TEXT NOT NULL DEFAULT 'seen',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);