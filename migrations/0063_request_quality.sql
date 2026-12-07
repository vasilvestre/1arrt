-- Quality/4K dimension on a request: which profile it targets and whether
-- it is a 4K request (Overseerr/Jellyseerr distinguish "Request" from
-- "Request 4K").
ALTER TABLE requests ADD COLUMN quality_profile_id TEXT;
ALTER TABLE requests ADD COLUMN is_4k INTEGER NOT NULL DEFAULT 0;
