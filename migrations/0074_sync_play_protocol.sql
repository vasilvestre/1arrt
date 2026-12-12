-- SyncPlay protocol parity: shared play queue, repeat/shuffle modes and
-- member presence.
--
-- Jellyfin keeps groups in memory and drops a member when its session ends.
-- We keep membership in SQLite instead, so each member carries a heartbeat
-- (`last_seen`) that a stale sweep uses in place of a session-end event.
ALTER TABLE sync_play_groups ADD COLUMN playing_index INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sync_play_groups ADD COLUMN repeat_mode TEXT NOT NULL DEFAULT 'RepeatNone';
ALTER TABLE sync_play_groups ADD COLUMN shuffle_mode TEXT NOT NULL DEFAULT 'Sorted';

ALTER TABLE sync_play_group_members ADD COLUMN user_name TEXT NOT NULL DEFAULT '';
ALTER TABLE sync_play_group_members ADD COLUMN last_seen INTEGER NOT NULL DEFAULT 0;

CREATE TABLE IF NOT EXISTS sync_play_queue_items (
    playlist_item_id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL,
    item_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    FOREIGN KEY (group_id) REFERENCES sync_play_groups(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_sync_play_queue_items_group
    ON sync_play_queue_items(group_id, position);
