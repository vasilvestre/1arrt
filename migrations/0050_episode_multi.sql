CREATE TABLE episodes_new (
    id TEXT PRIMARY KEY,
    series_id TEXT NOT NULL,
    season INTEGER NOT NULL DEFAULT 1,
    episode INTEGER NOT NULL DEFAULT 1,
    title TEXT NOT NULL,
    path TEXT NOT NULL,
    air_date TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

INSERT INTO episodes_new (id, series_id, season, episode, title, path, air_date, created_at)
SELECT id, series_id, season, episode, title, path, air_date, created_at FROM episodes;

DROP TABLE episodes;
ALTER TABLE episodes_new RENAME TO episodes;
CREATE INDEX IF NOT EXISTS idx_episodes_series ON episodes(series_id, season, episode);
CREATE INDEX IF NOT EXISTS idx_episodes_path ON episodes(path);