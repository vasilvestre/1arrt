-- Granular per-user permissions, layered on top of the binary users.role
-- (admin/user) split. Kept deliberately narrow: each column gates one
-- action that already exists in the API.
--   allow_delete_media: gates DELETE /api/v1/items/{id} (mass delete/trash
--     of a library item).
--   allow_download: gates GET /api/v1/items/{id}/download (offline sync
--     download endpoint).
-- Absence of a row means "use the role-based default" (see
-- src/api/users.rs::default_permission): admins default to permissive,
-- regular users to restrictive, matching the behavior that existed before
-- this table so pre-existing accounts are unaffected.
CREATE TABLE IF NOT EXISTS user_permissions (
    user_id TEXT PRIMARY KEY,
    allow_delete_media INTEGER NOT NULL DEFAULT 0,
    allow_download INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);
