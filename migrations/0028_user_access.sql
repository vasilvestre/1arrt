CREATE TABLE IF NOT EXISTS user_libraries (
    user_id TEXT NOT NULL,
    library TEXT NOT NULL,
    PRIMARY KEY (user_id, library)
);

CREATE TABLE IF NOT EXISTS user_settings (
    user_id TEXT PRIMARY KEY,
    max_rating TEXT,
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);