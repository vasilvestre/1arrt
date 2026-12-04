# Sonarr — Feature Parity Notes

Product: Sonarr (PVR for TV series, Servarr family). Tracks series, monitors RSS/indexers, grabs releases, imports/rename, upgrades quality.

## 1. Library management

- Add series by metadata search (TVDB/TMDB): title, year, network, status.
- Root folders per instance; free space awareness; multiple root folders.
- Series entity: title, sort title, overview, status (continuing/ended/upcoming), network, genres, images, ratings, IDs (TVDB, TMDB, IMDb, TMDb), tags, quality profile, monitor option, path, season folder, series type (standard/anime/daily).
- Series types: Standard (S01E01), Daily (dated), Anime (absolute numbering).
- Monitor options: All, Future, Missing, Existing, First Season, Latest Season, None, Pilot, Recent, Monitor Specials.
- Season-level monitoring toggle; episode-level monitoring.
- Root folder per series; path; folder naming templates.
- Tags and per-tag indexer/download-client restrictions.
- Import lists (Trakt, IMDb, TMDB, TVDB, RSS, Plex watchlist, etc.) with filters and exclusions.
- Exclusion list (ignored titles/IDs).
- Bulk edit (quality profile, monitor, tags, root path, season folders) for selected series.
- Mass delete with trash (move to trash or delete files).
- Move/rename series folder.
- Collections? (Sonarr has series groups).
- Calendar: upcoming episodes, missing, cut-off unmet, grabbed, imported, failed.
- Wanted: missing episodes view; cut-off unmet view.
- History: grabbed, imported, failed, deleted, renamed, upgraded; filterable; per-series/episode.
- Queue: active downloads with state, progress, ETA, errors, import status, retry, remove, blocklist.
- Blacklist (failed releases) with reason and re-search.

## 2. Episodes

- Episode entity: series, season, episode number, absolute number, air date, title, overview, monitored, has file, file id, quality, language.
- Specials (Season 0) handling; multi-episode files (S01E01-E02).
- Episode file naming: season/episode, absolute, air date, multi-episode ranges.
- Manual import of episode files; matching to series/episode.
- Episode search (automatic/interactive) per episode/season/series.
- Season packs.

## 3. Release pipeline

- Indexers: Torznab, Newznab, RSS, Prowlarr (in-process here).
- Automatic search: RSS sync every N minutes; search missing on schedule; search cutoff unmet.
- Interactive search: per episode/season/series; list releases with score breakdown.
- Season pack search and grab.
- Quality profiles: allowed qualities list, upgrade until (cutoff) quality, minimum custom format score, upgrade allowed.
- Custom formats: name, conditions (regex, source, resolution, codec, HDR, channels, language, release group, edition, indexer, size, etc.), score. Score sum determines ranking.
- Custom format groups (group of CFs, score of highest).
- Release profiles (preferred/ignored words, required/ignored terms, size bounds, indexer, quality, language, etc.) — legacy-ish; preferred words.
- Delay profiles: wait X minutes/hours before grabbing; per-indexer delay.
- Restrictions: required words, ignored words, preferred words with scores.
- Scoring: deterministic, explainable, logged reason per decision (why grabbed/rejected).
- Blacklist failed releases with reason; auto-blocklist on import failure.
- Manual grab and re-grab; override quality.
- Queue with per-item state, ETA, errors, import status, retry, remove+blocklist.

## 4. Download clients

- qBittorrent, Transmission, Deluge, rTorrent, SABnzbd, NZBGet (DECISIONS: qBittorrent only for onerarrt, but keep trait).
- Categories per client; tags; priority; remove completed; remove failed.
- Post-import: seed ratio/time handling, category change, label.

## 5. Import and naming

- Hardlink when same device, copy fallback, move if enabled.
- Atomic transfer; partial files; no overwrites; trash instead of delete.
- Completed-download handling: scan, auto-import, manual import.
- Failed import report with reason.
- Rename with templates and sanitizing; multi-episode, anime absolute, specials, dated.
- Subtitle sidecar handling (move/copy alongside).
- Media info from ffprobe (duration, codecs, resolution).
- Import modes: move, copy, hardlink.

## 6. Naming templates

- Template engine with variables: {Series Title}, {season:00}, {episode:00}, {Episode Title}, {Quality Title}, {Release Group}, {Air Date}, {Absolute Episode}, {Series Year}, {MediaInfo}, etc.
- Folder and file templates per media type.
- Replace illegal chars, Windows reserved names, byte-safe truncation.
- Multi-episode ranges formatting.

## 7. Operations

- Tasks: RSS sync, search missing, refresh metadata, backup, housekeeping, health checks, update check.
- Task scheduling: interval, cron-like, manual trigger.
- Backup/restore DB + config.
- Health warnings: indexer down, client down, root missing, no free space, update available.
- Notifications: webhook, Discord, Telegram, email, ntfy, Gotify, Pushover, Slack, etc. with per-event triggers.
- Authentication: forms, API key, reverse-proxy header, OIDC (optional).
- Logs with levels and per-task context; log files.
- System: version, restart, update, paths.

## 8. Metadata

- Providers: TVDB, TMDB, IMDb, TMDb images, fanart.tv.
- Refresh series/episode metadata on schedule.
- Images: poster, fanart, banner, logo, clearlogo, thumb, etc.
- NFO read/write.

## 9. UI

- Series list (posters/table), series detail (seasons/episodes), calendar, wanted, queue, history, search, settings.
- Dark theme; responsive.

## 10. onerarrt mapping

- src/media (scan/metadata/matching), src/quality (profiles/CF/scoring), src/import, src/naming, src/download, src/rss, src/api. DB migrations 0003/0005/0007/0009/0010.