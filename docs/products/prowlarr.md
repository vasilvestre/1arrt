# Prowlarr — Feature Parity Notes

Product: Prowlarr (indexer manager/proxy, Servarr family). Role in onerarrt: central indexer catalog; indexers are stored once and reused in-process by Sonarr/Radarr/etc. (no HTTP sync). "Indexer sync" becomes in-memory updates to the same catalog.

## 1. Indexer management

- Indexer types: Torznab, Newznab, RSS, Prowlarr (proxy), plus 100+ built-in definitions.
- Built-in indexer definitions with periodic definition updates (download from Prowlarr repo).
- Add indexer by definition or custom URL; API key; categories; priority; tags.
- Indexer fields per definition: URL, API key, categories, search caps, download factor, minimum seeders, etc.
- Enable/disable per indexer; test indexer (caps check + search test).
- Bulk edit, bulk delete, bulk test, bulk update.
- Indexer stats: grabs, queries, failures, avg response time, last success.
- Indexer status/health: online, offline, unknown; last error.
- Proxy indexer for clients: Prowlarr exposes a Torznab/Newznab endpoint per indexer for external clients; here a local route reuses the same client.
- FlareSolverr-style challenge solving (Cloudflare/DDoS-Guard): optional interface, proxy URL per indexer.
- VPN/proxy support per indexer (proxy URL).
- User agent override.
- Rate limiting / delay between requests.
- Categories mapping (Torznab categories) and category sync.
- Indexer priority for search ordering.
- Tags on indexers for app restrictions.

## 2. Applications (sync targets)

- Register target apps: Sonarr, Radarr, Lidarr, Readarr, Whisparr, Mylar3, etc. with URL + API key.
- Sync indexers to apps (push indexer definitions). In onerarrt: direct in-process push to same catalog.
- Sync levels: full sync, add/remove only, etc.
- Per-app indexer tags (only sync indexers with matching tags).
- Test app connection.
- Bulk sync, sync all.
- Delete indexer from app on removal.

## 3. Search

- Interactive search across all indexers or selected.
- Search params: query, categories, indexer ids, limit, offset.
- Movie/TV/Music/Book search params (typed).
- Merge and dedup results; sort by seeders/size/date.
- Grab release (send to download client or *arr).
- Search history.

## 4. Indexer proxies

- Define indexer proxies (FlareSolverr, etc.): name, URL, tags.
- Assign proxies to indexers via tags.
- Test proxy.

## 5. Download clients (in Prowlarr)

- Manage download clients (qBittorrent, SABnzbd, NZBGet, etc.) for direct grabs.
- Categories, test.

## 6. History

- Grab history with indexer, release, date, download client, status.
- Filter by event type (grabbed, failed, etc.).

## 7. Tasks

- RSS sync, indexer update (definitions), backup, health check, cleanup.
- Task scheduling with intervals.

## 8. Settings

- General: instance name, URL base, API key, auth (forms, basic, none), analytics.
- Indexers: definition update interval, retention.
- Apps: sync settings.
- Download clients.
- Notifications: webhook, Discord, Telegram, email, etc.
- Media management: not applicable.
- UI: theme, language.

## 9. Notifications

- Webhook, Discord, Telegram, email, Slack, Pushover, Gotify, ntfy, etc.
- Per-event triggers: indexer added/removed, grab, health, update available.

## 10. Backup/restore

- Backup DB + config; restore.

## 11. Health checks

- Indexer down, no indexers, app sync failed, download client down, FlareSolverr down, etc.

## 12. API

- Full REST API under /api/v1 (indexers, applications, search, history, tasks, etc.) — see Prowlarr OpenAPI.

## 13. onerarrt mapping

- src/indexers/ handles Torznab/Newznab/Prowlarr kinds. Indexers persisted in SQLite (migrations 0002). Search merge in src/api. In-process catalog shared; no HTTP sync. Proxy indexer = local route. FlareSolverr = optional interface.