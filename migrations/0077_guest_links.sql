-- Guest viewing invitations: a tokenized link that opens a view-only session.
-- A session is one redemption of the link. Guest progress is keyed by session
-- so it never touches the owner's playback_state.
CREATE TABLE IF NOT EXISTS guest_links (
    id TEXT PRIMARY KEY,
    token TEXT NOT NULL UNIQUE,
    label TEXT NOT NULL DEFAULT '',
    scope TEXT NOT NULL DEFAULT 'library',
    item_id TEXT,
    expires_at TEXT NOT NULL,
    max_uses INTEGER,
    max_per_ip INTEGER,
    revoked_at TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS guest_sessions (
    id TEXT PRIMARY KEY,
    link_id TEXT NOT NULL,
    token TEXT NOT NULL UNIQUE,
    ip TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    last_seen TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS guest_progress (
    session_id TEXT NOT NULL,
    item_id TEXT NOT NULL,
    position_seconds REAL NOT NULL DEFAULT 0,
    watched INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY (session_id, item_id)
);

CREATE INDEX IF NOT EXISTS idx_guest_sessions_link ON guest_sessions(link_id);
CREATE INDEX IF NOT EXISTS idx_guest_sessions_ip ON guest_sessions(link_id, ip);
