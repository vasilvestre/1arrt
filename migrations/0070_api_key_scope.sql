-- A key is either read-only or allowed to write. Existing keys keep write
-- access so upgrading does not break a running integration.
ALTER TABLE api_keys ADD COLUMN scope TEXT NOT NULL DEFAULT 'read_write';
