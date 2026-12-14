# Feature Parity Progress

Status tracker for onerarrt against the products it copies. Update this file when a feature lands.

Legend:
- **Done**: implemented and tested.
- **Partial**: skeleton or limited subset.
- **Missing**: not implemented.
- **Blocked**: needs a real device, client, credential, or product decision that this environment cannot supply.

Last updated: 2026-12-09 (SyncPlay protocol parity: group wait, latency compensation, per-session routing, session-end presence).

## Summary

- Core catalog (scan, naming, import, trash): Done for the listed features. The watch loop polls on an interval, it is not inotify.
- Release pipeline (indexers, scoring, qBittorrent, queue): Done for the listed features.
- Metadata (TMDB/TVDB, images, NFO): Done. TVDB needs `ONERARRT_TVDB_API_KEY`; IMDb lookup goes through TMDB.
- Requests (Seerr-style): Done.
- Playback (direct/HLS, transcode, sessions): Done for software and NVIDIA hardware encoding. The hardware test skips on hosts without an encoder.
- Subtitles: Done.
- UI: Done for the listed screens. Playwright smoke tests exist as a script outside `check.sh`.
- Operations (tasks, health, backup, notifications, audit): Done.
- Interoperability: Done for migration importers and the core Jellyfin adapter. Optional Jellyfin endpoints are tracked by the blocked client matrix. DLNA direct play is done; transcoding is blocked on a real DLNA client. SyncPlay covers the full Jellyfin protocol surface, group wait and per-session routing included (see gap 10).

## Remaining gaps

1. Legacy import reads JSON or SQLite for Sonarr/Radarr series and movies, Prowlarr indexers, quality profiles, custom formats, Jellyfin users and watched state. Episodes and Emby databases are not imported.
2. The Jellyfin adapter implements the core endpoints clients need. Optional endpoints (Live TV, plugins, full transcode profiles) stay open and are tracked with the blocked client matrix.
3. DLNA advertises each item's real container (MP4, Matroska, WebM or MPEG-TS) and serves it from `/api/v1/items/{id}/stream`. Transcoding to a client profile needs a real DLNA device to validate, and none is on this host.
4. Hardware transcode was validated on an NVIDIA RTX 2060 with `h264_nvenc` (real HLS encode). VAAPI and QSV paths are probed but were not validated on this host. Run `cargo test --test playback detects_an_h264_encoder` to see whether this host exposes an encoder.
5. The Playwright end-to-end tests need Node, Chrome and ffmpeg. They start their own server, which `scripts/playwright-smoke.sh` builds with `--features syncplay`. `./check.sh` does not run them. Verified on 2026-12-09: `syncplay.spec.ts` 8/8 and `api.spec.ts` 12/12 pass; the canvas specs (`ui`, `player`, `settings`, `banner`) fail at coordinate clicks on this host, which needs a look.
6. TVDB search needs an API key. IMDb has identifier lookup only.
7. Trickplay images are generated on demand, not pre-generated for a whole library.
8. The filesystem watcher polls every tenth second with a configurable interval, so new files appear after a delay.
9. The Jellyfin client matrix needs real clients (Jellyfin Web, Findroid, Infuse, Emby mobile). This host has none.
10. SyncPlay implements Jellyfin's protocol surface (group create/join/leave/list/get, the shared play queue, pause/unpause/seek/stop, repeat and shuffle, and the `SyncPlayGroupUpdate`/`SyncPlayCommand` messages clients listen for), behind the `syncplay` feature flag. Group wait works as in Jellyfin: a buffering member holds the group in the `Waiting` state for up to 30 seconds or until every member reports `Ready`, `SetIgnoreWait` keeps a member out of the wait, and the held `Unpause` is released at the end. `Ping` latency moves `SyncPlayCommand.When` ahead of `EmittedAt`. Messages are routed per session through `/socket?api_key=<token>`. Membership ends on socket close, token revoke, `/Sessions/Logout`, or 15 minutes of silence. Queued items must exist in the library; there is no per-user folder policy, so `LibraryAccessDenied` only covers unknown items.
11. Runtime plugins cover notification formatters only: a WASM module loaded from `ONERARRT_PLUGINS_DIR` (default `plugins/`) formats a webhook body, assigned per target through `GET/POST /api/v1/plugins` or Settings > Notifications. Metadata-provider and subtitle-provider plugins are not implemented. See `docs/interop.md` §4.4, behind the `plugins` feature flag.

## 1. Library management

| Feature | Status | Notes |
|---|---|---|
| Add movie/series by metadata search | Done | search + Discover Add + `/items/add` + test |
| Root folders per media type | Done | DB + API + UI + `/api/v3/rootfolder` + test |
| Watch directory / library path setting (UI) | Done | Settings Library roots + API + test |
| Free-space awareness | Done | statvfs endpoint + Settings display + test |
| Settings by area | Done | Settings split into General, Playback, Audio & subtitles, Transcoding, Libraries, Downloads, Indexers, Notifications, Remote access; `?section=` deep links + e2e |
| Remote access settings (listen/allow-list/proxies/base URL) | Done | `GET/POST /settings/access` + `settings` table; `listen` (multi-address, live rebind), `allow_ips`, `trusted_proxies` (wired into the real header-trust check in `src/web/access/guard.rs`), basic auth, `base_url` (sub-path mount, needs a restart) + UI panel + tests. `enable_remote_access` is stored and shown but is UI-only: no bind-address/network gate is tied to it (see `docs/interop.md` section 2) |
| First-run setup | Done | Opens while no library folder is set (or from Settings / empty Home): language, folders, TMDB key, languages, download client, indexers, first scan + e2e |
| TMDB key from the UI | Done | Settings > General and the setup take the key, check it with TMDB, store it and switch providers without a restart; config.toml / env stay the fallback; the key is never echoed + test + e2e |
| Server branding | Done | Settings > General takes the server name, slogan and login disclaimer; `GET/POST /settings/general` stores them in `settings`; `/System/Info`, `/System/Info/Public`, `/System/Configuration` and `/Branding/Configuration` report them; empty reverts to `onerarrt` + test |
| Hardware transcoding choice (UI) | Done | `GET/POST /settings/transcode` saved in `settings`, wins over `ONERARRT_ENCODER` / `ONERARRT_VAAPI_DEVICE` + test + e2e |
| Preferred audio / subtitle language | Done | Picked when a video's tracks arrive (text subtitles first, one restart at most) + unit test |
| Required audio per quality profile | Done | `required_audio` rejects a release whose name lacks a required language (`missing required audio: <code>`); Latin American Spanish `es-419` and Castilian `es-ES` stay distinct; builtin `bilingual-1080p` needs English and `es-419`; a grab stores the requirement and the import checks the file's real audio tracks with ffprobe, refusing the import (blocklist + re-search) when one is missing + tests |
| Language tiers per quality profile | Done | `[[language_tiers]]` sets the order: audio tags first, subtitle tags as the fallback; the first tier a release satisfies adds its score and names the reason, and a release matching no tier is rejected; `VOSTFR` and `SUBFRENCH` count as subtitles, never as French audio; builtin `fr-1080p` asks for French audio then French subtitles, so a season with no dub still lands; the import audio check follows the matched tier; `GET /profiles` returns the tiers and the request form picks a profile + tests |
| Path per item | Done | `target_path` column + endpoint + test |
| Quality profile per item | Done | column + endpoint + test |
| Monitor mode (all/future/first/latest/none) | Done | backend + UI selector + tests |
| Tags and per-tag restrictions | Done | tags/item_tags + API + test |
| Import lists (Trakt/IMDb/TMDB/TVDB/RSS) | Done | table + CRUD + TMDB/Trakt/RSS/JSON sync + UI + tests |
| Exclusion lists | Done | `exclusions` table + API + scan skip + test |
| Bulk edit | Done | bulk API + Library Select mode + test |
| Mass delete with trash | Done | delete endpoint + trash move + test |
| Move/rename | Done | move endpoint + relocation test |
| Collections (Radarr) | Done | table + API + screen + Jellyfin BoxSets + tests |
| Studios/networks | Done | table + API + screen + test |
| Calendar | Done | `/api/v1/calendar` + Calendar screen + test |
| History | Done | imports table + `/api/v1/history` + History screen; each row shows a readable date and a success/danger badge |
| Wanted/missing | Done | `/api/v1/wanted` + Wanted screen + test |
| Season view: downloaded vs. missing episodes | Done | `/api/v1/items/{id}/episodes` matches the series on TMDB and serves every episode with its name, synopsis, air date, runtime, rating, still and an `on_disk` flag computed from the `episodes` table; the Seasons screen plays a file, requests what is missing per episode and per season + test |
| Item page: cast, crew, genres, runtime | Done | `/api/v1/items/{id}/details` returns the TMDB overview, tagline, genres, rating, runtime, status and credits (12 cast with photos, key crew), plus the library facts `added_at` (file mtime), `quality_profile` and `monitored`. The detail page shows them as chips, fact stats, person cards, a per-minute readable duration, an added date and a row of crew. Items TMDB does not know still open with their library facts |
| Content in the viewer's language | Done | The Settings language chips store `ui_language` with the branding, so the choice survives a reload. `display_language` falls back to it when no personal `metadata_language` is set, and the detail, season and episode endpoints pass it to TMDB, which returns the localized synopsis, tagline, genres, season name and episode names. Localized titles the provider sends are kept in `metadata_json`, so series tiles show the provider title of the show (`L'Attaque des Titans`, `Jujutsu Kaisen`) instead of the folder name; a boot task backfills those translations for items matched before they were stored, 500 per start, so the grid is localized without opening a tile. The UI labels, the Watch bar, the detail, season and episode pages and the TMDB production status all follow the same setting. A `?lang=` in the address still wins. Locale codes: TMDB takes `fr` or `fr-BE`; a region TMDB has no entry for falls back to the base language, and `fr-CA` really differs (`Danse Lascive`). `tmdb_language` lowercases the code, accepts two letters plus an optional two-letter region, maps the internal `es-419`/`es-005` to `es-MX`, and drops anything else so TMDB never answers in English by accident. TVDB is a matching source only, never a text source: its search answers `tvdb_id` as a string and names a Japanese series in Japanese, so `tvdb::search` reads both number and string and keeps the `translations.eng` title for scoring. An anime matched on TVDB still gets a TMDB id for the synopsis, cast and translations, so the anime pages stay in the viewer's language. Fetching is cached per language, not per user: `metadata_cache` keys carry the code (`tmdb:tv:1429:fr`), so two viewers of the same language share one entry and the server never calls TMDB twice for it. The stored `metadata_json` is language neutral (it keeps the whole translations map), and an episode tile title is only materialized when the viewer reads in the shared interface language, so a personal `metadata_language` cannot freeze the tiles of everyone else |
| Subtitle search per file, scored and retimed | Done | The detail and episode pages carry a Subtitles panel. `GET /api/v1/items/{id}/subtitles/search?lang=` probes the file with ffprobe, searches every configured provider (Subdl when its key is set, OpenSubtitles when its key is set, Gestdown always, no key) and hands back srt, vtt and ass payloads, unpacking a zip archive when a provider answers with one. Keys are stored from Settings > General > Metadata > Subtitles and never leave the server; the panel shows which provider each hit came from. A WEB-DL file and a WEBRip subtitle count as the same source, and a provider's own language case (`FR`) is written lowercase so the sidecar joins the rest of the library and scores every hit against the release name (resolution, source, release group, edition, frame rate, downloads). Providers are a registry: `SubtitleProvider` has `name`, `search`, `download`, `providers()` lists OpenSubtitles (only when `ONERARRT_OPENSUBTITLES_API_KEY` is set) and Gestdown (`api.gestdown.info`, no key, series only, looks shows up by TMDB id then seasons/episodes, maps our two-letter codes to the Addic7ed names it expects, and compares a show name without its year because Gestdown writes `Attack on Titan (2013)`; an episode search sends the show folder name, since a release file name matches no show). A failing provider is skipped and logged, so one dead service never empties the panel. Each row also carries a chip naming the provider that offered it, and the download posts `{provider, id}` back. Each row shows the score, a chip per signal with ✓ or ✗, and the language, hearing-impaired and machine-translation flags. `POST /api/v1/items/{id}/subtitles/fetch` downloads the picked file, rescales every cue when the provider frame rate differs from the file, writes `{stem}.{lang}.{srt,vtt}` next to the media and records it in `subtitles`. Imports call the same path with `auto_fetch`, which only takes a hit scoring 60 or more, skips languages that already have a sidecar, and falls back to the interface language when the `subtitle_languages` setting is empty. Scoring and retiming live in `src/media/subtitle_match.rs` with unit tests; `tests/requests/api.rs` covers the endpoint end to end |
| Episode page: synopsis, still, guest cast | Done | `/api/v1/items/{id}/episode-details` finds the series on TMDB, then serves the episode name, synopsis, air date, runtime, rating, still, file size and the per-episode credits (guest cast + key crew). Episode rows on the Seasons screen open it, so one episode reads like one film + test |
| Library tiles: resolution and monitor state | Done | `caption()` reads the resolution out of the file name (`2160p` shows as `4K`) and appends `Not monitored` when `monitor_mode = none`; the Library toolbar shows the number of matching titles and its filters follow the UI language |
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
| Credential-free reverse proxy | Done | `any /api/v1/download-clients/{id}/proxy/*path` with a per-client `proxy_token` (header or `?token=`), logs in with stored credentials, forwards method/body/content-type, rejects traversal + test + proxy URL and token shown once in Settings > Downloads |
| Categories/tags | Done | persisted + sent to qBittorrent + test |
| Hardlink/copy/move | Done | import module + tests |
| Atomic transfer, no overwrite, trash | Done | import module + tests |
| Completed-download scan | Done | `/api/v1/import/scan` + UI + test |
| Manual import | Done | `POST /api/v1/import/manual` + test |
| Failed import report | Done | `/import/failures` + test |
| Rename templates | Done | naming module + golden tests |
| Subtitle sidecar handling | Done | scan detection + download/upgrade sidecars + tests |
| Media info (ffprobe) | Done | `/media-info` + test |
| Downloads screen: state counts, time left, speed and controls | Done | Active / Queued / Completed come from the client's `progress`, and a Down speed total from `dlspeed`. Each row shows size, state, `eta` as `12 min left`, the current speed, the connected seeds and the ratio, plus Pause/Resume and Remove buttons backed by `POST /api/v1/downloads/{hash}/pause|resume` and `DELETE /api/v1/downloads/{hash}`. Under the queue, `Recent grabs` lists what the pipeline took and where it stands (state, failure reason, progress), so a grab that never reached the library is visible + test |
| Attention banner | Done | `components::attention_banner` shows a failure the user can act on, on every screen, with one button to the screen that fixes it: failed grabs open Downloads, a missing TMDB key opens Settings. It is not dismissible, so it stays until the cause is gone + gallery story |
| Download client: live queue | Done | A qBittorrent client saved from Settings is used for the whole queue: `POST /api/v1/download-clients` stores it and swaps the live client without a restart, `GET /api/v1/download-clients/{name}/health` reports reachability, app and WebAPI versions plus up/down speed, and the Downloads screen lists the real torrents. The seed count is the swarm count (`num_complete`), not the connected seeds, so a finished torrent no longer reads `0 seeds` |
| Global queue in the sidebar | Done | Under the title count, `activity_line` shows what the pipeline is doing right now (`2 downloads running · 1 waiting`) from the `downloads` list the app already loads, and hides itself when nothing runs. A request no longer disappears into silence |
| Library health: stale scan | Done | `GET /api/v1/stats` reports `days_since_scan` from `scan_runs` with julianday arithmetic, so no timestamp format is assumed and a never-scanned library returns null. The attention banner says "No scan for 9 days" once a week passes, with a `Run a scan` button that posts `scan` + test |
| Copy an error message | Done | Canvas text cannot be selected, so `status_banner` and `attention_banner` carry a `Copy` button beside `Dismiss` / the action. It writes the message to the clipboard with `navigator.clipboard.writeText` (`client::copy_text`, browser only, no-op natively), which is what a user needs to paste a failure into a report. The two button labels come from `i18n`, and the Discover screen no longer repeats the same message under the page + gallery story |
| Loading placeholders | Done | `components::skeleton` and `components::skeleton_lines` draw muted blocks in the shape of the content while a request runs: the Library grid, the Home shelves, the detail synopsis, the episode synopsis and the season rows. The empty text only appears once the answer arrived (`state.library_loaded`), so a slow scan no longer looks like an empty library + gallery story |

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
| Library posters | Done | `GET /items/{id}/poster` matches the file on TMDB once, saves the match, serves the picture; series share their first episode's lookup + test |
| Collections/playlists/genres/people | Done | collections/playlists + genre/person tables, Jellyfin items endpoints, tests |
| Scan incremental/real-time watch | Done | polling watcher + `/api/v1/watch` + test |
| Identify/manual match | Done | `/items/{id}/identify` + test |
| NFO read/write | Done | read/write endpoint + test |
| Trickplay/chapters/intro | Done | chapters + cached trickplay + intro range endpoint + tests |

## 6. Playback

| Feature | Status | Notes |
|---|---|---|
| Direct play/direct stream/transcode | Done | Auto decision, HTTP Range, `/api/v1/items/{id}/playback-info` |
| HLS fMP4 | Done | `/api/v1/items/{id}/master.m3u8`; browser HLS needs native support |
| Transcode quality and speed | Done | `quality=auto|source|1080p|720p|480p|360p`, `speed=fast|balanced|quality` |
| Hardware transcode | Done | VAAPI/QSV/NVENC probe + `h264_nvenc` validated on RTX 2060; real-encode test is `--ignored` to avoid GPU contention |
| Remote GPU dispatch (rrffmpeg) | Optional | `rrffmpeg` feature + `ONERARRT_FFMPEG=rrffmpeg` |
| Track selection | Done | audio track index applied in HLS + test (subtitles off) |
| Resume/watched state | Done | `playback_state` table; player saves position on pause, stop and quality change |
| Continue watching / Next up / series pages | Done | `/api/v1/items` carries resume, watched, season and episode; Home shelves, series episode list, mark watched + tests |
| Sessions/remote control | Done | list/detail + playing/progress/stop + ping/logout + admin revoke (`DELETE /Sessions/{id}`, `/api/v1/sessions/{id}`) with token invalidation + `ForceLogout` + test + Settings > Sessions UI |
| Sync/offline | Done | manifest + download + Jellyfin Download + test |
| SyncPlay (group watch) | Done | Full Jellyfin route and message surface: groups, shared play queue, pause/unpause/seek/stop, repeat and shuffle, group wait, latency compensation, per-session routing, `SyncPlayGroupUpdate`/`SyncPlayCommand`; behind `syncplay` feature flag. No per-user library policy; see gap 10 |

## 7. Users and security

| Feature | Status | Notes |
|---|---|---|
| Local users/roles | Done | users CRUD + roles + argon2 password + test |
| Per-user permissions | Done | `allow_delete_media` + `allow_download` on top of the role; `/api/v1/users/{user}/permissions` + enforced on delete/download + test + Settings > Users UI |
| Libraries per user | Done | table + API + test |
| Parental controls | Done | max_rating + API + test |
| Password reset/Quick Connect | Done | reset + Quick Connect + test |
| API keys | Done | api_keys table + CRUD + X-Api-Key middleware + test |
| Reverse proxy/OIDC | Done | middleware + user persistence + test |
| Guest links | Done | `/g/<token>` creates a view-only guest session limited by opens, viewers per IP and expiry (`guest_links`, `guest_sessions`); the `guest` role is allowlisted to read/playback routes and the invited item or library, writes are 403 except the guest's own `guest_progress`; admin CRUD at `/api/v1/guest-links` + Settings > Guest links + test |

## 8. Jellyfin/Emby protocol

| Feature | Status | Notes |
|---|---|---|
| REST endpoints | Done | Jellyfin core items/sessions/playback + `/api/v3` + Seerr with tests; `/System/Info` reports `12.4.0` (override `ONERARRT_JELLYFIN_VERSION`) |
| WebSocket | Done | `/socket` upgrade + session/scan events + keepalive + test |
| Audio tracks and per-user default language | Done | `PlaybackInfo` and `MediaSources` report one `MediaStream` per real audio track (ffprobe) and set `DefaultAudioStreamIndex` from the user's `audio_language` player setting, then the file's default track, then the first track + unit tests. The client matrix stays blocked; no real clients on this host |
| Per-user library display language | Done | TMDB `translations` are stored in `metadata_json` when an item is matched. `GET /api/v1/items`, `/items/latest`, `/items/{id}` and the Jellyfin item lists show the title in the viewer's `metadata_language` player setting, falling back to the original title, then to the `default` row. Exact code first, then the base language (`es-419` -> `es`). Overviews are stored but not yet shown translated |
| Multi-version files (separate per-language copies) | Done | `media_item_copies` stores extra files of an item; movies group by folder, so a second file in the same folder is a copy, not a second movie. Playback picks the copy whose audio matches the player's preferred language; `MediaSources` lists one source per file, preferred first, each with a stable `MediaSourceId` that streaming and transcoding resolve. Series episodes and music tracks stay one item per file |
| DLNA | Blocked | direct play per container + ConnectionManager/GetProtocolInfo + tests; transcoding needs a real DLNA client, none on this host |
| Plugin system (runtime plugins) | Partial | WASM notification formatters loaded from `ONERARRT_PLUGINS_DIR`, assigned per target via `/api/v1/plugins`; metadata/subtitle plugin kinds not implemented. See `docs/interop.md` §4.4, `plugins` feature flag |

## 9. Requests (Seerr)

| Feature | Status | Notes |
|---|---|---|
| Request movie/series/season/episode | Done | season/episode fields + API + Seerr + test |
| Approval workflow | Done | approve/decline + Seerr + tests; the Requests screen shows who asked and when (`created_at`) |
| Request from the library search | Done | Library search also asks TMDB once typing pauses; titles not on disk show their poster and a Request button (request + approve) + e2e |
| Quotas | Done | table + API + enforcement + test |
| Request quality/4K dimension | Done | `quality_profile_id` + `is_4k` columns + Seerr `qualityProfileId`/`is4k` + test |
| Per-user request permissions | Done | `can_request`, `can_request_4k`, `max_quality_profile_id` in user settings, enforced on create + test + Settings > Users UI |
| Auto-approval | Done | `auto_approve` / `auto_approve_4k` in `/settings/requests`, auto-approved requests get `approved` + audit + test + Settings > Request rules UI |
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
| Automations | Done | release-grab `automations` table + CRUD + run + test |
| Torrent lifecycle rules | Done | `torrent_rules` table + CRUD + `/run?dry_run=` + 60s loop + tests + Settings > Automation UI |
| Cross-seed | Done | table + title matching + test |
| Backups/restore | Done | CLI backup + tests |
| Orphan scan | Done | `/orphans` + test |
| Per-tracker stats | Done | `GET /api/v1/download-clients/{name}/tracker-stats` aggregates torrents, size and average ratio per tracker host, skipping `**` pseudo-trackers; admin-gated + test + Settings > Torrents UI |
| Instance health and torrent browsing | Done | `GET /api/v1/download-clients/{name}/health` (reachability, versions, speed) and `.../torrents` (live list, admin-gated); 400 for non-qBittorrent, 404 for unknown name + tests + Settings > Torrents UI |
| RSS feeds and rules | Done | qBittorrent `rss/*` client + `/download-clients/{name}/rss/feeds` and `/rss/rules` (list/add/remove, list/set/remove) + wiremock test + Settings > Automation UI |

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
| Tasks (scan only) | Done | scheduled_tasks with scan/rss/backup kinds + UI + test + `docs/screenshots/tasks-kinds.png`. The table shows a readable start (`8 Dec 2026, 12:46`) and the run duration from `started_at`/`finished_at` |
| Scheduled jobs | Done | The Tasks screen lists every scheduled job with its kind, its cadence in plain words (`Every day`), its last run and its next run (`next_run` computed by the server from `last_run`/`created_at` plus `interval_seconds`). Each row has a Delete button. The form picks the cadence from four buttons instead of asking for seconds |
| Backup/restore | Done | CLI + tests |
| Health checks | Done | `/api/v1/debug/health` + test |
| Notifications | Done | table + CRUD + dispatch + Settings UI + test |
| Audit log | Done | audit_log + `/api/v1/audit` + test |
| In-app log viewer | Done | bounded redacted tracing buffer + admin-only `/api/v1/debug/logs` with `level`/`tail` + Settings > Operations + tests |
| Rate limiting/lockout | Done | per-IP 300 req/min middleware + unit test |
| Metrics | Done | /metrics + tests |
| Inbound webhooks (download client completion) | Done | `webhooks_in` feature flag (implies `arr`); `POST /api/v1/webhooks/download/{client_id}` + per-client token issued once on creation + test + shown once in Settings > Downloads |

## 14. Interoperability (docs/interop.md)

| Feature | Status | Notes |
|---|---|---|
| Sonarr/Radarr JSON import | Done | `onerarrt import-legacy --source sonarr|radarr --file export.json` writes catalog rows + test |
| Prowlarr JSON import | Done | indexer rows from JSON export + test |
| Direct SQLite migration | Done | Sonarr/Radarr/Prowlarr/Jellyfin SQLite read-only import + tests |
| Quality profile/custom format import | Done | numeric quality ids resolved, `allowed` respected, source-prefixed names, custom format names; tested against real Sonarr/Radarr DBs |
| User and watched-state import | Done | Jellyfin users + path-matched resume/watched state + tests |
| Playwright end-to-end tests | Done | `scripts/playwright-smoke.sh`; 54 tests (UI clicks, playback, transcode, settings, banner, API, SyncPlay protocol) against a self-started server; the script builds the binary with `--features syncplay`; needs Node, Chrome, ffmpeg, so not in `check.sh` |
| Jellyfin client compatibility matrix | Blocked | protocol matrix in `docs/jellyfin-compat.md`; needs a real client, none on this host |

Run the end-to-end tests (they start their own server):

```bash
./scripts/playwright-smoke.sh
```

## 15. Cross-cutting

| Feature | Status | Notes |
|---|---|---|
| Status banner | Done | The shell shows `state.status` above the page, with a Dismiss button, so a failed scan or a refused save stays on screen instead of vanishing under the next message |
| Home counters | Done | Home shows the library totals from `/api/v1/stats` (`412 titles`, `Movies · 50`, ...) and each shelf title carries its card count |
| Multi-language UI | Done | EN/FR/ES/DE + selector + screenshot |
| Subtitles | Done | embedded detection + sidecars + search/download/upgrade |
| Search across media | Done | `/search/all` + test. The Search screen also draws the three groups it returns (`In your library`, `Asked for`, `Subtitles`) above the release table, and `?screen=Search&q=title` fills the box and runs both searches |
| Indexer filter on release search | Done | The Search screen pills are buttons. Picking one keeps only that indexer's releases, `All indexers` shows every result, and the screen shows a `N releases` count |
| Keyboard shortcuts/a11y | Done | chords + ARIA roles + screenshot |



## Next

Two rows need a real device: the Jellyfin client matrix and DLNA transcoding. Run a client against a staging server to unblock them. The remaining code work is the optional Jellyfin endpoints. Run `./check.sh` and `deslop-please` before reporting completion.