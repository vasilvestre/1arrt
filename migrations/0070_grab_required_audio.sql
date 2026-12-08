-- The audio languages a grab must really carry, copied from the item's quality
-- profile at grab time (comma separated). The import checks them against the
-- downloaded file's real tracks; an empty value means no requirement.
ALTER TABLE grabs ADD COLUMN required_audio TEXT NOT NULL DEFAULT '';
