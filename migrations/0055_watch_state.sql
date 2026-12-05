CREATE TABLE IF NOT EXISTS watch_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    interval_seconds INTEGER NOT NULL DEFAULT 0,
    last_run TEXT
);

INSERT OR IGNORE INTO watch_state (id) VALUES (1);