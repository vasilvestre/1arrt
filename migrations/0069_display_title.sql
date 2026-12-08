-- A readable name shown instead of the raw release filename: a cleaned-up
-- guess at scan time, replaced by the matched provider's own title once one
-- is found. NULL falls back to `title`.
ALTER TABLE media_items ADD COLUMN display_title TEXT;
