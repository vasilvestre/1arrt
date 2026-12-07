-- A notification target can opt into a loaded plugin's formatter instead
-- of the default JSON body. NULL (the default) keeps today's behavior.
ALTER TABLE notifications ADD COLUMN plugin TEXT;
