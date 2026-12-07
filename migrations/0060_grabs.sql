-- One row per release sent to a download client: the grab-to-library state machine.
-- grabbed -> downloading -> imported, or failed; untracked when no info hash is known.
CREATE TABLE IF NOT EXISTS grabs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    hash TEXT,
    state TEXT NOT NULL,
    progress REAL NOT NULL DEFAULT 0,
    progress_at TEXT NOT NULL,
    request_id INTEGER,
    item_id TEXT,
    error TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_grabs_state ON grabs(state);
CREATE INDEX IF NOT EXISTS idx_grabs_hash ON grabs(hash);
