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
- Playback (direct/HLS, transcode, sessions): Partial; direct play/HLS, quality and resume are implemented.
- Subtitles: Partial.
- UI: Partial.
- Operations (tasks, health, backup, notifications, audit): Partial.

We are far from basic feature parity. Example gaps: there is no UI to set a watch directory or a library path per media type (movies, anime, series, music). Roots exist only in config.toml. Many *arr features (monitor modes, bulk edit, calendar, wanted views) are missing.

## 1. Library management

| Feature | Status | Notes |
|---|---|---|
| Add movie/series by metadata search | Partial | API search exists; full add flow partial |
| Root folders per media type | Partial | DB + API + UI + `/api/v3/rootfolder` |
| Watch directory / library path setting (UI) | Partial | Settings screen "Library roots" section (movies/TV/anime/music/trash) |
| Free-space awareness | Partial | `GET /api/v1/free-space` via statvfs per root |
| Path per item | Missing | media_items.path only; no configurable per-item path |
| Quality profile per item | Partial | `quality_profile` column + `POST /api/v1/items/{id}/profile` |
| Monitor mode (all/future/first/latest/none) | Partial | backend + Item detail UI selector + screenshot |
| Tags and per-tag restrictions | Partial | `tags`/`item_tags` tables + API |
| Import lists (Trakt/IMDb/TMDB/TVDB/RSS) | Partial | table + CRUD + TMDB/Trakt/RSS/JSON sync + UI add/sync |
| Exclusion lists | Partial | `exclusions` table + API + scan skip |
| Bulk edit | Partial | backend + Library multi-select UI + bulk monitor mode |
| Mass delete with trash | Partial | `DELETE /api/v1/items/{id}` trashes file when trash root set |
| Move/rename | Partial | naming module exists; orchestration partial |
| Collections (Radarr) | Partial | table + API + screen + Jellyfin `/Collections` BoxSets |
| Studios/networks | Partial | `studios` table + API + Studios screen |
| Calendar | Partial | `GET /api/v1/calendar` + Calendar screen |
| History | Partial | imports table; no full history view |
| Wanted/missing | Partial | `GET /api/v1/wanted` + Wanted screen in nav |
| Cut-off unmet | Partial | `/api/v1/cutoff-unmet` + `/items/{id}/upgrade` search/grab |

## 2. Release pipeline

| Feature | Status | Notes |
|---|---|---|
| Indexer management (Torznab/Newznab/Prowlarr) | Partial | CRUD + test + search merge + `/api/v3/indexer` |
| RSS sync every N minutes | Partial | rss module; scheduling partial |
| Quality profiles | Partial | builtin+DB profiles; scoring; `/api/v3/qualityprofile` |
| Custom formats with scores | Partial | quality::CustomFormat; persistence partial |
| Release profiles / preferred words | Partial | `release_profiles` table + API |
| Delay profiles | Partial | `delay_profiles` table + API |
| Restrictions (required/ignored/size) | Partial | `restrictions` table + API + search filtering |
| Scoring explainable | Partial | score reasons logged partially |
| Blacklist | Partial | `blacklist` table + API + search filtering |
| Manual grab / re-grab | Partial | API search; grab flow partial |
| Queue with state/ETA/errors | Partial | `/api/v3/queue` + downloads module |
| Season packs / multi-episode | Partial | naming supports; pipeline partial |

## 3. Download and import

| Feature | Status | Notes |
|---|---|---|
| qBittorrent client | Partial | Web API v2; login/add/list/remove |
| Transmission/Deluge/SABnzbd/NZBGet | Missing | qBittorrent only (per DECISIONS) |
| Categories/tags | Partial | save_path/category fields |
| Hardlink/copy/move | Partial | import module |
| Atomic transfer, no overwrite, trash | Partial | import module |
| Completed-download scan | Partial | `/api/v1/import/scan` + UI button |
| Manual import | Partial | `POST /api/v1/import/manual` |
| Failed import report | Partial | `GET /api/v1/import/failures` |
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
| TMDB/TVDB/IMDb providers | Partial | TMDB search/detail + `/metadata/find` for IMDb/TVDB ids |
| Images (poster/backdrop/logo) | Partial | |
| Collections/playlists/genres/people | Partial | Collections CRUD; Jellyfin /Genres, /Persons, /Studios, /Playlists, Similar |
| Scan incremental/real-time watch | Partial | incremental scan done; watcher missing |
| Identify/manual match | Partial | `POST /api/v1/items/{id}/identify` sets tmdb_id |
| NFO read/write | Partial | `GET/POST /api/v1/items/{id}/nfo` read/write movie.nfo/tvshow.nfo |
| Trickplay/chapters/intro | Partial | chapters endpoint + ffmpeg-generated cached trickplay JPEGs |

## 6. Playback

| Feature | Status | Notes |
|---|---|---|
| Direct play/direct stream/transcode | Done | Auto decision, HTTP Range, `/api/v1/items/{id}/playback-info` |
| HLS fMP4 | Done | `/api/v1/items/{id}/master.m3u8`; browser HLS needs native support |
| Transcode quality and speed | Done | `quality=auto|source|1080p|720p|480p|360p`, `speed=fast|balanced|quality` |
| Hardware transcode | Partial | Local VAAPI/QSV/NVENC probe and encode |
| Remote GPU dispatch (rrffmpeg) | Optional | `rrffmpeg` feature + `ONERARRT_FFMPEG=rrffmpeg` |
| Track selection | Partial | Audio/subtitle pickers are display-only |
| Resume/watched state | Done | `playback_state` table; player saves position on pause, stop and quality change |
| Sessions/remote control | Partial | `/Sessions` list/detail + playing/progress/stop |
| Sync/offline | Partial | `/api/v1/sync/manifest` + `/items/{id}/download` + Jellyfin `/Items/{id}/Download` |

## 7. Users and security

| Feature | Status | Notes |
|---|---|---|
| Local users/roles | Partial | auth module |
| Libraries per user | Partial | `user_libraries` table + API + test |
| Parental controls | Partial | `user_settings.max_rating` + API + test |
| Password reset/Quick Connect | Missing | |
| API keys | Partial | |
| Reverse proxy/OIDC | Partial | proxy/bearer middleware, persists users, optional required auth |

## 8. Jellyfin/Emby protocol

| Feature | Status | Notes |
|---|---|---|
| REST endpoints | Partial | src/jellyfin (items/latest/counts, seasons/episodes, theme, bootstrap) + `/api/v3` + Seerr |
| WebSocket | Partial | `/socket` upgrade + session/playback broadcast + keepalive |
| DLNA | Partial | SSDP + description + Browse + SCPD + event subscription |

## 9. Requests (Seerr)

| Feature | Status | Notes |
|---|---|---|
| Request movie/series/season/episode | Partial | requests table + API + Seerr `/api/v1/request` |
| Approval workflow | Partial | requests approve/decline + Seerr `/request/{id}/approve|decline` |
| Quotas | Partial | `request_quotas` table + API + enforcement in create_request |
| Discovery (trending/popular) | Partial | TMDB integration partial |
| Availability status | Partial | Seerr `/api/v1/media` with status codes |
| Notifications | Partial | `notifications` table + CRUD API + dispatch helper + Settings UI |
| User management/roles | Partial | `users` table + Seerr `/user/{id}/requests` |
| Watchlist import | Partial | `watchlist` table + API + import into requests |
| Issue reporting | Partial | `issues` + comments tables + Seerr `/api/v1/issue` |
| Comments/audit log | Partial | audit_log + issue comments API |

## 10. Subtitles (Bazarr)

| Feature | Status | Notes |
|---|---|---|
| Embedded detection | Partial | ffprobe |
| External sidecar naming | Partial | subtitle scan detection + `/api/v1/subtitles` + Subtitles screen |
| Search/download (OpenSubtitles) | Partial | provider + `/api/v1/subtitles/search` + download + Subtitles UI |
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
| Tasks (scan only) | Partial | scheduled tasks table + scheduler + Tasks UI creation + screenshot |
| Backup/restore | Partial | CLI |
| Health checks | Partial | debug health |
| Notifications | Partial | `notifications` table + CRUD API + dispatch helper + Settings UI |
| Audit log | Partial | |
| Rate limiting/lockout | Partial | per-IP 300 req/min middleware (429), off in debug builds for local dev |
| Metrics | Partial | /metrics |

## 15. Cross-cutting

| Feature | Status | Notes |
|---|---|---|
| Multi-language UI | Partial | EN/FR dictionary + Settings language selector + `?lang=fr` |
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