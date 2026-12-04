CREATE TABLE IF NOT EXISTS metadata_cache (
    key TEXT PRIMARY KEY,
    provider TEXT NOT NULL,
    fetched_at TEXT NOT NULL,
    ttl_seconds INTEGER NOT NULL,
    body TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_metadata_cache_provider ON metadata_cache(provider);
