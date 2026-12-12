-- Group-wait negotiation and latency compensation.
--
-- Jellyfin holds a group while a member buffers: members report Buffering and
-- Ready, the group enters `Waiting` until the last one is ready or 30 seconds
-- pass. `speaks_wait` marks a member that has sent one of those requests, so a
-- plain client that never does is not held back forever.
ALTER TABLE sync_play_group_members ADD COLUMN is_buffering INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sync_play_group_members ADD COLUMN ignore_wait INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sync_play_group_members ADD COLUMN speaks_wait INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sync_play_group_members ADD COLUMN ping INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sync_play_group_members ADD COLUMN playlist_item_id TEXT NOT NULL DEFAULT '';
ALTER TABLE sync_play_groups ADD COLUMN wait_deadline INTEGER;
