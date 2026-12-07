# Qui — Feature Parity Notes

Product: qui (autobrr/qui) — fast, single-binary qBittorrent web UI: multi-instance management, automations, cross-seed, backups, reverse proxy. Role in onerarrt: qBittorrent client UI capabilities (onerarrt uses qBittorrent as download client; qui-style management is optional).

## 1. Core

- Single binary, no dependencies.
- Multi-instance: manage multiple qBittorrent instances from one place.
- Large collections (thousands of torrents).
- Themeable: built-in color themes + custom themes (license).
- Base URL / subdirectory behind reverse proxy.
- OIDC SSO.
- Multi-language (English, German, French, Italian, Czech, Ukrainian, Korean, Brazilian Portuguese, Simplified/Traditional Chinese, Catalan) with browser detection.

## 2. Torrent management

- Tags, categories, saved filter views.
- Torrent creation, export.
- Magnet link handling (register as browser handler).
- Tracker reannounce (reannounce stalled torrents).
- Set location, rename, recheck, force start, super seeding, sequential download, first/last piece priority.
- File priority, torrent priority.
- Speed limits per torrent, share limits (ratio/seed time).
- Delete with/without data.

## 3. Automations

- Rule-based torrent management with conditions and actions (delete, pause, tag, limit speeds).
  - onerarrt: `torrent_rules` table, `POST /api/v1/torrent-rules/{id}/run?dry_run=`, evaluated every 60s by the arr loop. Conditions: `older_than_days`, `completed_before_days`, `seeding_time_hours`, `ratio_at_least` (AND). Actions: pause, delete (no files), tag. Speed limits and UI remaining.
- Cross-seed awareness.

## 4. Orphan scan

- Find and remove files not used by any torrent.

## 5. Backups & restore

- Scheduled snapshots with incremental, overwrite, complete restore modes.

## 6. Cross-seed

- Find and add matching torrents across trackers.
- Autobrr webhook integration.
- Hardlink mode (requires filesystem access).

## 7. Dashboard

- Transfer of last 24h, live speed, per-instance, live updates over SSE.

## 8. Search

- Search Torznab indexers and send results to an instance.

## 9. RSS

- qBittorrent RSS feeds and auto-download rules.

## 10. Reverse proxy

- Transparent qBittorrent proxy for external apps (autobrr, Sonarr, Radarr) without credential sharing.

## 11. Incognito mode

- Disguise torrents as Linux ISOs for screen sharing/screenshots.

## 12. Browser extensions

- Chrome/Firefox extensions to add magnet/torrent links.

## 13. onerarrt mapping

- onerarrt's download module (src/download) implements qBittorrent Web API v2 client. qui-style multi-instance management and automations are optional; core torrent ops covered by qBittorrent itself. No need to reimplement qBittorrent UI fully; onerarrt focuses on *arr pipeline.<|end|><|start|>write to=assistant<|channel|>analysis<|message|>Created file successfully: docs/products/qui.md