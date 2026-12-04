# Radarr — Feature Parity Notes

Product: Radarr (movie collection manager, Servarr family). Tracks movies, monitors indexers, grabs releases, imports/rename, upgrades quality, collections.

## 1. Library management

- Add movie by metadata search (TMDB): title, year, studio, etc.
- Root folders per instance; free space awareness.
- Movie entity: title, sort title, original title, overview, status (announced/inCinemas/released/deleted), studio, genres, runtime, certification, year, release date (digital/physical/theatrical), ratings, images, IDs (TMDB, IMDb, TVDB), path, quality profile, monitored, tags, minimum availability (announced/inCinemas/released), collection, folder.
- Monitor options: Movie only, Movie and Collection, None (plus collection monitoring).
- Minimum availability setting per movie (when to search/grab).
- Root folder per movie; path; folder naming.
- Tags and per-tag indexer/download-client restrictions.
- Import lists (Trakt, IMDb, TMDB, Letterboxd, Plex, etc.) with filters/exclusions.
- Exclusion list.
- Bulk edit (quality profile, monitored, tags, root path, minimum availability).
- Mass delete with trash.
- Move/rename movie folder.
- Collections (movie sets): auto-create collection, monitor collection, add all movies in collection.
- Studios and networks views.
- Calendar: upcoming (theatrical/digital/physical), missing, cut-off unmet.
- Wanted: missing movies; cut-off unmet.
- History: grabbed, imported, failed, deleted, renamed, upgraded.
- Queue.

## 2. Release pipeline

- Indexers: Torznab, Newznab, RSS, Prowlarr.
- Automatic search: RSS sync, search missing, search cutoff unmet, search on add.
- Interactive search per movie with release list + score breakdown.
- Quality profiles: allowed qualities, upgrade until cutoff, minimum CF score.
- Custom formats: conditions and scores (same engine as Sonarr).
- Custom format groups.
- Release profiles / preferred words (legacy).
- Delay profiles.
- Restrictions: required/ignored/preferred terms, size bounds, indexer flags.
- Scoring explainable.
- Blacklist.
- Manual grab, re-grab, override.

## 3. Download and import

- Same as Sonarr (clients, hardlink/copy/move, atomic, trash, completed scan, manual import, failed report).
- Multi-version movies (different qualities kept).
- Extras handling.

## 4. Naming and files

- Folder/file templates: {Movie Title} ({Release Year}) {Quality Full}, etc.
- Sanitizing, truncation.
- Collection folders.

## 5. Metadata

- Providers: TMDB (primary), IMDb, fanart.tv.
- Images: poster, fanart/backdrop, logo, disc, clearlogo, etc.
- NFO read/write.
- Refresh on schedule.

## 6. Operations

- Same as Sonarr: tasks, backup/restore, health, notifications, auth, logs.
- Update check.

## 7. UI

- Movies (posters/table), movie detail, collections, calendar, wanted, queue, history, search, settings.

## 8. onerarrt mapping

- Shared *arr engine in src/media, src/quality, src/import, src/naming, src/download. Movie kind in media_items. Collections as metadata grouping.