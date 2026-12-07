-- Per-user request permissions, alongside the existing max_rating parental
-- control in user_settings: whether a user may request media at all,
-- whether they may request 4K, and an optional quality-profile cap.
ALTER TABLE user_settings ADD COLUMN can_request INTEGER NOT NULL DEFAULT 1;
ALTER TABLE user_settings ADD COLUMN can_request_4k INTEGER NOT NULL DEFAULT 0;
ALTER TABLE user_settings ADD COLUMN max_quality_profile_id TEXT;
