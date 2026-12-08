# Feature inventory and implementation plan

Goal: one Rust process replaces Sonarr, Radarr, Lidarr, Prowlarr, Bazarr, Overseerr/Jellyseerr and Jellyfin/Emby, with no cross-process communication. Components call each other in-process through traits and channels, never over HTTP or plugins.

## 1. *arr family (Sonarr, Radarr, Lidarr, Prowlarr)

### Library management
- Add movie/series/artist by metadata search.
- Root folders per media type; free-space awareness.
- Path, quality profile and monitor mode per item.
- Monitor: all, future, first season, latest season, none.
- Tags and per-tag indexer/download-client restrictions.
- Import lists (Trakt, IMDb, TMDB, TVDB, RSS) and exclusion lists.
- Bulk edit, mass delete with trash, move/rename.
- Collections (Radarr) and studios/networks.
- Calendar (upcoming, missing, cut-off unmet).
- History (grabbed, imported, failed, deleted).
- Wanted/missing and cut-off unmet views.

### Release pipeline
- Indexer management (Torznab, Newznab, Prowlarr, RSS).
- Search: automatic, interactive, season pack, episode, movie.
- RSS sync every N minutes.
- Quality profiles: allowed qualities, upgrade until, cutoff.
- Custom formats with scores, regex, source, resolution, codec, HDR, language, release group, edition.
- Required audio per profile: reject a release whose name lacks it, then check the file's real audio tracks at import (for example English plus Latin American Spanish).
- Release profiles and preferred words.
- Delay profiles (wait before grabbing).
- Restrictions: required/ignored terms, size bounds, indexer flags.
- Scoring: deterministic, explainable, logged reason per decision.
- Blacklist/list of failed releases with reason.
- Manual grab and re-grab.
- Queue with per-item state, ETA, errors, import status.

### Download and import
- qBittorrent, Transmission, Deluge, NZBGet, SABnzbd clients.
- Categories, tags, post-import ratio handling.
- Hardlink when same device, copy fallback, move only if enabled.
- Atomic transfer, partial files, no overwrites, trash instead of delete.
- Completed-download scan, manual import, failed-import report.
- Rename with templates and sanitizing; multi-episode, anime absolute, specials, dated.
- Subtitle sidecar handling.
- Media info from ffprobe.

### Naming and files
- Template engine: quality, codecs, channels, group, ids, original title, air date, absolute number.
- Folder/file templates per media type.
- Replace illegal characters, Windows reserved names, byte-safe truncation.
- Episode file naming with season/episode, multi-episode ranges.

### Operations
- Tasks: RSS sync, search missing, refresh metadata, backup, housekeeping, health checks.
- Backup/restore of database and config.
- Health warnings (indexer down, client down, root missing, no free space).
- Notifications: webhook, Discord, Telegram, email, ntfy, Gotify, Pushover.
- Authentication: forms, API key, reverse-proxy header.
- Logs with levels and per-task context.

### Prowlarr specifics
- Central indexer catalog with definitions and updates.
- Sync indexers to apps; here sync is a direct in-process push, no HTTP.
- Indexer stats, search test, caps check.
- Proxy indexer for clients; here a local route reuses the same client.
- FlareSolverr-style challenge solving is optional; keep an interface.

## 2. *seer family (Overseerr, Jellyseerr, Ombi)

- User requests: movie, series, season, episode.
- Approval workflow (auto-approve, manual, admin only).
- Quotas per user and per period.
- Discovery: trending, popular, upcoming, by genre/studio/network.
- Availability status: unknown, requestable, pending, processing, available, partially available.
- Notifications to users and admins.
- User management, roles, local and external identity.
- Watchlist/import from Jellyfin/Emby/Plex; here direct DB read, no API.
- Issue reporting (playback, subtitles, audio).
- Request comments and audit log.
- Search integration with the same indexer engine.
- "Request more seasons" and season-level availability.

## 3. Jellyfin/Emby

### Library
- Movies, shows, seasons, episodes, music, music videos, books.
- Metadata providers: TMDB, TVDB, IMDb, MusicBrainz, OpenSubtitles, fanart.
- Images: posters, backdrops, logos, thumbs; local and remote, caching, resizing.
- Collections, playlists, genres, studios, people.
- Library scan, incremental, real-time watch, metadata refresh.
- Identify and manual match, image selection.
- NFO read/write interoperability.
- Trickplay/preview thumbnails.
- Chapters and intro detection.

### Playback
- Direct play, direct stream, transcode.
- HLS fMP4, DASH optional.
- Hardware transcode: VAAPI, QSV, NVENC/NVDEC, VideoToolbox, AMF.
- Remote GPU dispatch (optional, `rrffmpeg` feature): build with `--features rrffmpeg` and set `ONERARRT_FFMPEG=rrffmpeg`. Every transcode and encoder probe then goes through [rrffmpeg](https://github.com/vasilvestre/rrffmpeg), which runs the job on a worker over SSH. rrffmpeg's own config holds the worker list, capabilities and path maps.
- Software fallback, tone mapping, subtitle burn-in.
- Track selection: audio, subtitle, quality, bitrate. Each real audio track is reported as a Jellyfin stream, and the user's preferred language picks the default one.
- Library titles in each user's language: TMDB translations are stored with each match, and list and detail views show the title in the viewer's metadata language, falling back to the original title.
- Multi-version movies: a second file in the same movie folder (another language, another cut) is another copy of the same entry, not a second movie. Playback and Jellyfin sources pick the copy matching the preferred language.
- Resume, watched state, favorites, playlists.
- Sessions and remote control.
- Sync/download for offline.
- Live TV and DVR (optional, out of V1).

### Users and security
- Local users, roles, libraries per user.
- Password reset, Quick Connect, API keys.
- Parental controls and ratings.
- Activity log and device management.

### Clients and protocol
- Jellyfin REST + WebSocket, Emby-compatible subset.
- DLNA (optional).
- Plugin system: deliberately not implemented; compile-time features instead.
- Hardware detection and encoder capability reporting.

## 4. qBittorrent ("qui" UI ecosystem)

- Add torrent by magnet, URL, file.
- Categories and tags, save path per category.
- Queue limits, speed limits, ratio and seed time limits.
- Sequential download, first/last piece priority.
- RSS auto-download rules.
- Search plugins: replaced by our indexer engine, no plugin runtime.
- IP filtering, proxy, alternative speed limits.
- Web API v2 session auth, cookie handling.
- Torrent state machine and progress.
- Tracker list, peers, pieces (read-only stats).
- "Set location", rename, recheck, force start.

## 5. Cross-cutting features

- Multi-language UI and metadata.
- Subtitles: embedded detection, external sidecars, search/download (Bazarr).
- Notifications and webhooks.
- Backup/restore.
- Metrics and health.
- Audit log.
- Rate limiting and lockout.
- Search across all media types.
- Keyboard shortcuts and accessibility.

## 6. Architecture rules for this project

No cross-platform communication means:
- One process, one SQLite database (WAL), one config.
- Components are Rust modules with traits; calls are direct function calls.
- "Indexer sync" and "app sync" become in-memory updates to the same catalog.
- Notifications are an internal bus, not HTTP calls between services.
- Jellyfin, *arr and *seer APIs are adapters over the same domain services.
- External network calls happen only to metadata providers, indexers and download clients.

Direct exchange:
- `Arc<DomainServices>` shared by API, Jellyfin, scheduler, importer.
- `tokio::sync::broadcast` for events (scan finished, grab, import, play state).
- Watch channels for live queue and session state.
- No serialization between internal components.
- Database is the durable event log; in-memory state is derived.

## 7. Performance and memory plan

Targets: idle RSS under 120 MB, scan 20 000 files under 60 s on SSD, HLS start under 3 s, one transcode slot default, no per-request allocation storms.

- Streaming: zero-copy file serving with `tokio::fs` + `hyper` body; no full file in memory.
- Scans: parallel walk with bounded workers, mtime+size fast path, batched upserts in one transaction.
- Metadata: cache with TTL in SQLite, deduplicated in-flight requests, ETag support.
- Images: on-disk cache, resized variants, immutable cache headers.
- Search: merge results in memory, cap per indexer, parallel indexer calls with timeout.
- DB: WAL, prepared statements, indexes on path/mtime/kind, `PRAGMA synchronous=NORMAL`.
- Transcode: one ffmpeg process per session, segment cleanup, no buffering entire output.
- Memory: `Arc<str>` for repeated strings, bounded channels, no unbounded queues.
- Scheduling: one timer wheel; no per-task thread.

## 8. Installation plan

- One binary + ffmpeg.
- `./onerarrt serve` with `config.toml`.
- Docker image under 600 MB, multi-stage, wasm embedded.
- No Node, no Python, no plugin runtime, no external database.
- Config secrets from env or 0600 file.
- Backup command copies SQLite with `VACUUM INTO` and config.

## 9. Implementation phases

1. **Core catalog** (done): scan, rebuild, naming, import, trash, ffprobe.
2. **Release pipeline** (in progress): indexers with API keys, scoring, qBittorrent, queue, auto-import, history, blacklist.
3. **Metadata**: TMDB, TVDB, IMDb IDs, MusicBrainz; matching queue; images; NFO.
4. **Requests**: Overseerr-style request flow, quotas, approvals, availability, notifications.
5. **Playback**: direct/HLS, hardware transcode, resume, tracks, sessions, Jellyfin/Emby API.
6. **Subtitles**: detection, sidecar naming, OpenSubtitles provider, burn-in.
7. **UI**: Sonarr/Radarr-quality screens for all of the above, plus discovery and calendar.
8. **Operations**: tasks UI, health, backup/restore, metrics, notifications, audit.
9. **Hardening**: 20k-file benchmark, memory budget, image size, docs.

## 10. Deliberate exclusions

- Plugin runtimes (Jellyfin plugins, Prowlarr definitions as code).
- Multi-instance and server-to-server sync.
- Live TV/DVR in V1.
- Books/Readarr in V1.
- Bundled JS framework or Node.
- Cross-process RPC between internal components.
