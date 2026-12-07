-- A per-download-client token that lets another tool (a Sonarr/Radarr
-- equivalent, an autobrr equivalent, ...) reach the download client through
-- onerarrt's reverse proxy without ever being given the real qBittorrent
-- credentials. See `/api/v1/download-clients/{id}/proxy/*path`.
ALTER TABLE download_clients ADD COLUMN proxy_token TEXT;
