-- How the last metadata match attempt went: NULL (never tried), 'matched',
-- 'needs_confirmation' (ambiguous, see metadata_json.match_candidates) or
-- 'unmatched'. Lets the API list items waiting on a human to pick.
ALTER TABLE media_items ADD COLUMN match_status TEXT;
