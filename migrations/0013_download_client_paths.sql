-- Add save_path and category columns to download_clients.
ALTER TABLE download_clients ADD COLUMN save_path TEXT;
ALTER TABLE download_clients ADD COLUMN category TEXT;