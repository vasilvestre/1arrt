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
| Add movie/series by metadata search | Done | search + Discover Add + `/items/add` + test |
| Root folders per media type | Done | DB + API + UI + `/api/v3/rootfolder` + test |
| Watch directory / library path setting (UI) | Done | Settings Library roots + API + test |
| Free-space awareness | Done | statvfs endpoint + Settings display + test |
| Path per item | Done | `target_path` column + endpoint + test |
| Quality profile per item | Done | column + endpoint + test |
| Monitor mode (all/future/first/latest/none) | Done | backend + UI selector + tests |
| Tags and per-tag restrictions | Done | tags/item_tags + API + test |
| Import lists (Trakt/IMDb/TMDB/TVDB/RSS) | Done | table + CRUD + TMDB/Trakt/RSS/JSON sync + UI + tests |
| Exclusion lists | Done | `exclusions` table + API + scan skip + test |
| Bulk edit | Done | bulk API + Library selection UI + test |
| Mass delete with trash | Done | delete endpoint + trash move + test |
| Move/rename | Done | move endpoint + relocation test |
| Collections (Radarr) | Done | table + API + screen + Jellyfin BoxSets + tests |
| Studios/networks | Done | table + API + screen + test |
| Calendar | Done | `/api/v1/calendar` + Calendar screen + test |
| History | Done | imports table + `/api/v1/history` + History screen |
| Wanted/missing | Done | `/api/v1/wanted` + Wanted screen + test |
| Cut-off unmet | Done | `/cutoff-unmet` + `/upgrade` + test |

## 2. Release pipeline

| Feature | Status | Notes |
|---|---|---|
| Indexer management (Torznab/Newznab/Prowlarr) | Done | CRUD + test + search + `/api/v3/indexer` |
| RSS sync every N minutes | Done | config API + background loop + releases table + test |
| Quality profiles | Done | builtin+DB profiles + scoring + `/api/v3/qualityprofile` |
| Custom formats with scores | Done | CustomFormat + persistence + trash apply test |
| Release profiles / preferred words | Done | table + API + required/ignored/preferred applied in search + test |
| Delay profiles | Done | table + API + test |
| Restrictions (required/ignored/size) | Done | table + API + search filtering + test |
| Scoring explainable | Done | `/quality/explain` + test |
| Blacklist | Done | table + API + search filtering + test |
| Manual grab / re-grab | Done | `/items/{id}/regrab` search/rank/grab + dry-run + test |
| Queue with state/ETA/errors | Done | `/api/v3/queue` + downloads module + test |
| Season packs / multi-episode | Done | naming + multi-episode import into episodes table + test |

## 3. Download and import

| Feature | Status | Notes |
|---|---|---|
| qBittorrent client | Done | Web API v2 + tests |
| Transmission/Deluge/SABnzbd/NZBGet | Done | qBittorrent + Transmission + Deluge + SABnzbd + NZBGet + tests |
| Categories/tags | Done | persisted + sent to qBittorrent + test |
| Hardlink/copy/move | Done | import module + tests |
| Atomic transfer, no overwrite, trash | Done | import module + tests |
| Completed-download scan | Done | `/api/v1/import/scan` + UI + test |
| Manual import | Done | `POST /api/v1/import/manual` + test |
| Failed import report | Done | `/import/failures` + test |
| Rename templates | Done | naming module + golden tests |
| Subtitle sidecar handling | Done | scan detection + download/upgrade sidecars + tests |
| Media info (ffprobe) | Done | `/media-info` + test |

## 4. Naming and files

| Feature | Status | Notes |
|---|---|---|
| Template engine | Done | naming module + golden tests |
| Folder/file templates per type | Done | naming_templates table + API + importer + test |
| Sanitizing, truncation | Done | naming module + tests |
| Multi-episode/anime/specials/dated | Done | naming module + golden tests |

## 5. Metadata (Jellyfin/Emby)

| Feature | Status | Notes |
|---|---|---|
| TMDB/TVDB/IMDb providers | Done | TMDB + TVDB search + `/metadata/find` + tests |
| Images (poster/backdrop/logo) | Done | TMDB image proxy with allowlist + cache headers + test |
| Collections/playlists/genres/people | Done | collections/playlists + genre/person tables, Jellyfin items endpoints, tests |
| Scan incremental/real-time watch | Done | polling watcher + `/api/v1/watch` + test |
| Identify/manual match | Done | `/items/{id}/identify` + test |
| NFO read/write | Done | read/write endpoint + test |
| Trickplay/chapters/intro | Partial | ffprobe-backed chapters + ffmpeg cached trickplay JPEGs |

## 6. Playback

| Feature | Status | Notes |
|---|---|---|
| Direct play/direct stream/transcode | Done | Auto decision, HTTP Range, `/api/v1/items/{id}/playback-info` |
| HLS fMP4 | Done | `/api/v1/items/{id}/master.m3u8`; browser HLS needs native support |
| Transcode quality and speed | Done | `quality=auto|source|1080p|720p|480p|360p`, `speed=fast|balanced|quality` |
| Hardware transcode | Done | VAAPI/QSV/NVENC probe, env override, decode/encode args, endpoints, tests |
| Remote GPU dispatch (rrffmpeg) | Optional | `rrffmpeg` feature + `ONERARRT_FFMPEG=rrffmpeg` |
| Track selection | Done | audio track index applied in HLS + test (subtitles off) |
| Resume/watched state | Done | `playback_state` table; player saves position on pause, stop and quality change |
| Sessions/remote control | Done | list/detail + playing/progress/stop + ping/logout + test |
| Sync/offline | Done | manifest + download + Jellyfin Download + test |

## 7. Users and security

| Feature | Status | Notes |
|---|---|---|
| Local users/roles | Done | users CRUD + roles + argon2 password + test |
| Libraries per user | Done | table + API + test |
| Parental controls | Done | max_rating + API + test |
| Password reset/Quick Connect | Done | reset + Quick Connect + test |
| API keys | Done | api_keys table + CRUD + X-Api-Key middleware + test |
| Reverse proxy/OIDC | Done | middleware + user persistence + test |

## 8. Jellyfin/Emby protocol

| Feature | Status | Notes |
|---|---|---|
| REST endpoints | Partial | src/jellyfin (policy/session/items/playback) + `/api/v3` + Seerr |
| WebSocket | Done | `/socket` upgrade + session/scan events + keepalive + test |
| DLNA | Partial | SSDP + description + root containers + filtered Browse + capabilities + eventing |

## 9. Requests (Seerr)

| Feature | Status | Notes |
|---|---|---|
| Request movie/series/season/episode | Done | season/episode fields + API + Seerr + test |
| Approval workflow | Done | approve/decline + Seerr + tests |
| Quotas | Done | table + API + enforcement + test |
| Discovery (trending/popular) | Done | `/api/v1/discover` trending/popular + test |
| Availability status | Done | Seerr `/media` status codes + test |
| Notifications | Done | table + CRUD + dispatch + Settings UI + test |
| User management/roles | Done | users table + Seerr user requests + test |
| Watchlist import | Done | table + API + import into requests + test |
| Issue reporting | Done | issues + comments + Seerr API + test |
| Comments/audit log | Done | audit log + issue comments + tests |

## 10. Subtitles (Bazarr)

| Feature | Status | Notes |
|---|---|---|
| Embedded detection | Done | ffprobe subtitle streams in media-info + test |
| External sidecar naming | Done | scan detection + `/api/v1/subtitles` + screen + test |
| Search/download (OpenSubtitles) | Done | provider + search/download + UI + tests |
| Upgrade | Done | single + bulk upgrade + tests |
| Burn-in | Done | `subtitle=burn` burns external SRT sidecar + test |

## 11. Autobrr-style automation

| Feature | Status | Notes |
|---|---|---|
| IRC announces | Done | networks + ingestion + filter match/grab + test |
| RSS feeds (generic) | Done | rss_feeds table + CRUD + sync into rss_releases + test |
| Filtering | Done | table + CRUD + `/filters/test` + test |
| Push to clients/*arr | Done | push_targets table + `/api/v1/push` + test |

## 12. Qui-style qBittorrent UI

| Feature | Status | Notes |
|---|---|---|
| Multi-instance | Done | registry + per-grab selection + test |
| Automations | Done | table + CRUD + run + test |
| Cross-seed | Done | table + title matching + test |
| Backups/restore | Done | CLI backup + tests |
| Orphan scan | Done | `/orphans` + test |

## 13. Configarr/TRaSH sync

| Feature | Status | Notes |
|---|---|---|
| Built-in quality profiles | Done | profiles/ tomls + tests |
| Custom formats from guides | Done | table + apply + test |
| Scheduled sync | Done | sources + manual/background sync + test |
| Preview/dry-run | Done | preview diff + apply + test |

## 14. Operations

| Feature | Status | Notes |
|---|---|---|
| Tasks (scan only) | Done | scheduled_tasks with scan/rss/backup kinds + UI + test |
| Backup/restore | Done | CLI + tests |
| Health checks | Done | `/api/v1/debug/health` + test |
| Notifications | Done | table + CRUD + dispatch + Settings UI + test |
| Audit log | Done | audit_log + `/api/v1/audit` + test |
| Rate limiting/lockout | Done | per-IP 300 req/min middleware + unit test |
| Metrics | Done | /metrics + tests |

## 15. Cross-cutting

| Feature | Status | Notes |
|---|---|---|
| Multi-language UI | Done | EN/FR/ES/DE + selector + screenshot |
| Subtitles | Done | embedded detection + sidecars + search/download/upgrade |
| Search across media | Done | `/search/all` + test |
| Keyboard shortcuts/a11y | Done | chords + ARIA roles + screenshot |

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