-- Several files for one library entry: a movie that ships as one English copy
-- and one Latin American Spanish copy is one item with two playable files, like
-- Jellyfin's multiple media sources. The item keeps its own file in
-- `media_items.path`; the extra copies are listed here.
CREATE TABLE IF NOT EXISTS media_item_copies (
    path TEXT PRIMARY KEY,
    item_id TEXT NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
    size INTEGER NOT NULL DEFAULT 0,
    mtime TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_item_copies_item ON media_item_copies(item_id);

-- The movie folder groups the files of one movie. Backfilled by the next scan.
ALTER TABLE media_items ADD COLUMN folder TEXT;
