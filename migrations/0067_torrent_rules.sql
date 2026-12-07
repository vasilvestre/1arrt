-- Torrent-lifecycle automation: rules that act on torrents already in a
-- download client based on age, seeding time, completed-at date, or ratio.
-- Distinct from the `automations` table (release-filter-to-grab pipeline).
CREATE TABLE IF NOT EXISTS torrent_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    conditions TEXT NOT NULL DEFAULT '{}',
    action TEXT NOT NULL,
    action_param TEXT,
    enabled INTEGER NOT NULL DEFAULT 1,
    download_client TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
