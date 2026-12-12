-- Group wait outcome.
--
-- A play held back by a wait is resumed when the wait ends: the group remembers
-- that an `Unpause` was pending. `speaks_wait` from 0075 is not needed: the wait
-- is driven by `is_buffering` alone, and a member that never reports buffering
-- never blocks the group.
ALTER TABLE sync_play_groups ADD COLUMN pending_unpause INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sync_play_group_members DROP COLUMN speaks_wait;
