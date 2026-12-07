-- SyncPlay groups (Jellyfin-compatible shared-playback-position/pause/seek
-- across sessions). One row per group holds the shared playback state;
-- membership is a join table rather than an array column, matching the
-- tags/item_tags pattern (migrations/0017_tags.sql).
CREATE TABLE IF NOT EXISTS sync_play_groups (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    item_id TEXT,
    position_ticks INTEGER NOT NULL DEFAULT 0,
    is_paused INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sync_play_group_members (
    group_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    PRIMARY KEY (group_id, session_id),
    FOREIGN KEY (group_id) REFERENCES sync_play_groups(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_sync_play_group_members_session
    ON sync_play_group_members(session_id);
