-- Per-client token for inbound download-completion webhooks (`webhooks_in` feature).
ALTER TABLE download_clients ADD COLUMN webhook_token TEXT;
