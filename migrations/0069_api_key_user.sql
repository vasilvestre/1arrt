-- A key bound to a user acts as that user: same id, name and role.
-- `ON DELETE SET NULL` turns the key back into a server key when its user goes away.
ALTER TABLE api_keys ADD COLUMN user_id TEXT REFERENCES users(id) ON DELETE SET NULL;
