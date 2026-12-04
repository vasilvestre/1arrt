# Feature Parity Progress

Status tracker for onerarrt against the products it copies. Honest: most features are missing or partial. Update this file as features land.

Legend:
- **Done**: implemented and tested.
- **Partial**: skeleton or limited subset.
- **Missing**: not implemented.

Last updated: 2026-12-04.

## Summary

- Core catalog (scan, naming, import, trash): Partial.
- Release pipeline (indexers, scoring, qBittorrent, queue): Partial.
- Metadata (TMDB/TVDB, images, NFO): Partial.
- Requests (Seerr-style): Partial.
- Playback (direct/HLS, transcode, sessions): Partial.
- Subtitles: Partial.
- UI: Partial.
- Operations (tasks, health, backup, notifications, audit): Partial.

We are far from basic feature parity. Example gaps: there is no UI to set a watch directory or a library path per media type (movies, anime, series, music). Roots exist only in config.toml. Many *arr features (monitor modes, bulk edit, calendar, wanted views) are missing.

## 1. Library management

| Feature | Status | Notes |
|---|---|---|
| Add movie/series by metadata search | Partial | API search exists; full add flow partial |
| Root folders per media type | Partial | config.toml `[roots]` only; no DB table, no UI CRUD |
| Watch directory / library path setting (UI) | Missing | No screen to set movies/anime/series/music paths |
| Free-space awareness | Missing | |
| Path per item | Missing | media_items.path only; no configurable per-item path |
| Quality profile per item | Partial | profiles table exists; per-item link missing |
| Monitor mode (all/future/first/latest/none) | Missing | |
| Tags and per-tag restrictions | Missing | |
| Import lists (Trakt/IMDb/TMDB/TVDB/RSS) | Missing | |
| Exclusion lists | Missing | |
| Bulk edit | Missing | |
| Mass delete with trash | Partial | import module has trash; no UI/bulk |
| Move/rename | Partial | naming module exists; orchestration partial |
| Collections (Radarr) | Missing | |
| Studios/networks | Missing | |
| Calendar | Missing | |
| History | Partial | imports table; no full history view |
| Wanted/missing | Missing | |
| Cut-off unmet | Missing | |

## 2. Release pipeline

| Feature | Status | Notes |
|---|---|---|
| Indexer management (Torznab/Newznab/Prowlarr) | Partial | CRUD + test + search merge |
| RSS sync every N minutes | Partial | rss module; scheduling partial |
| Quality profiles | Partial | builtin profiles; DB storage; scoring exists |
| Custom formats with scores | Partial | quality::CustomFormat; persistence partial |
| Release profiles / preferred words | Missing | |
| Delay profiles | Missing | |
| Restrictions (required/ignored/size) | Missing | |
| Scoring explainable | Partial | score reasons logged partially |
| Blacklist | Partial | imports status; explicit blacklist missing |
| Manual grab / re-grab | Partial | API search; grab flow partial |
| Queue with state/ETA/errors | Partial | downloads module; queue UI partial |
| Season packs / multi-episode | Partial | naming supports; pipeline partial |

## 3. Download and import

| Feature | Status | Notes |
|---|---|---|
| qBittorrent client | Partial | Web API v2; login/add/list/remove |
| Transmission/Deluge/SABnzbd/NZBGet | Missing | qBittorrent only (per DECISIONS) |
| Categories/tags | Partial | save_path/category fields |
| Hardlink/copy/move | Partial | import module |
| Atomic transfer, no overwrite, trash | Partial | import module |
| Completed-download scan | Missing | |
| Manual import | Missing | |
| Failed import report | Missing | |
| Rename templates | Partial | naming module |
| Subtitle sidecar handling | Partial | |
| Media info (ffprobe) | Partial | |

## 4. Naming and files

| Feature | Status | Notes |
|---|---|---|
| Template engine | Partial | naming module |
| Folder/file templates per type | Partial | |
| Sanitizing, truncation | Partial | |
| Multi-episode/anime/specials/dated | Partial | |

## 5. Metadata (Jellyfin/Emby)

| Feature | Status | Notes |
|---|---|---|
| TMDB/TVDB/IMDb providers | Partial | metadata_cache; providers partial |
| Images (poster/backdrop/logo) | Partial | |
| Collections/playlists/genres/people | Missing | |
| Scan incremental/real-time watch | Partial | incremental scan done; watcher missing |
| Identify/manual match | Missing | |
| NFO read/write | Missing | |
| Trickplay/chapters/intro | Missing | |

## 6. Playback

| Feature | Status | Notes |
|---|---|---|
| Direct play/direct stream/transcode | Partial | streaming module |
| HLS fMP4 | Partial | |
| Hardware transcode | Missing | |
| Track selection | Partial | |
| Resume/watched state | Partial | |
| Sessions/remote control | Partial | |
| Sync/offline | Missing | |

## 7. Users and security

| Feature | Status | Notes |
|---|---|---|
| Local users/roles | Partial | auth module |
| Libraries per user | Missing | |
| Parental controls | Missing | |
| Password reset/Quick Connect | Missing | |
| API keys | Partial | |
| Reverse proxy/OIDC | Missing | |

## 8. Jellyfin/Emby protocol

| Feature | Status | Notes |
|---|---|---|
| REST endpoints | Partial | src/jellyfin |
| WebSocket | Missing | |
| DLNA | Missing | |

## 9. Requests (Seerr)

| Feature | Status | Notes |
|---|---|---|
| Request movie/series/season/episode | Partial | requests table + API |
| Approval workflow | Partial | |
| Quotas | Missing | |
| Discovery (trending/popular) | Partial | TMDB integration partial |
| Availability status | Partial | |
| Notifications | Missing | |
| User management/roles | Partial | |
| Watchlist import | Missing | |
| Issue reporting | Missing | |
| Comments/audit log | Partial | audit_log exists |

## 10. Subtitles (Bazarr)

| Feature | Status | Notes |
|---|---|---|
| Embedded detection | Partial | ffprobe |
| External sidecar naming | Partial | |
| Search/download (OpenSubtitles) | Missing | |
| Upgrade | Missing | |
| Burn-in | Partial | streaming |

## 11. Autobrr-style automation

| Feature | Status | Notes |
|---|---|---|
| IRC announces | Missing | |
| RSS feeds (generic) | Partial | |
| Filtering | Missing | |
| Push to clients/*arr | Partial | |

## 12. Qui-style qBittorrent UI

| Feature | Status | Notes |
|---|---|---|
| Multi-instance | Missing | |
| Automations | Missing | |
| Cross-seed | Missing | |
| Backups/restore | Partial | CLI backup |
| Orphan scan | Missing | |

## 13. Configarr/TRaSH sync

| Feature | Status | Notes |
|---|---|---|
| Built-in quality profiles | Partial | profiles/ tomls |
| Custom formats from guides | Missing | |
| Scheduled sync | Missing | |
| Preview/dry-run | Missing | |

## 14. Operations

| Feature | Status | Notes |
|---|---|---|
| Tasks (scan only) | Partial | scan_runs |
| Backup/restore | Partial | CLI |
| Health checks | Partial | debug health |
| Notifications | Missing | |
| Audit log | Partial | |
| Rate limiting/lockout | Missing | |
| Metrics | Partial | /metrics |

## 15. Cross-cutting

| Feature | Status | Notes |
|---|---|---|
| Multi-language UI | Missing | |
| Subtitles | Partial | |
| Search across media | Partial | |
| Keyboard shortcuts/a11y | Missing | |

## Known critical gaps (basic parity)

1. No UI or API to set watch directories / library paths per media type (movies, anime, series, music). Roots are config.toml only.
2. No monitor modes for series/movies.
3. No calendar, wanted, or history views.
4. No bulk edit or mass delete UI.
5. No user/library permission management UI.
6. No notifications.
7. No scheduled tasks beyond scan.
8. No subtitle provider search/download.
9. No hardware transcode.
10. No WebSocket for Jellyfin clients.

## Next

Close the critical gaps first, starting with library path management and monitor modes. Run `./check.sh` before reporting completion.