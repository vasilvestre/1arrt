# Bazarr — Feature Parity Notes

Product: Bazarr (subtitle manager companion to Sonarr/Radarr). Monitors library, searches subtitle providers, downloads sidecars, upgrades, syncs.

## 1. Core

- Companion to Sonarr/Radarr: reads library info (series/movies/episodes) from them or direct disk scan.
- Per-item language profiles (wanted languages, forced, hearing impaired).
- Automatic subtitle search on new media and periodic.
- Manual search: list matching subtitles, pick, download with proper name.
- Subtitle upgrade: periodically search for better quality; replace.
- Embedded subtitle detection: treat embedded as downloaded (optional); ignore PGS/VobSub/ASS.
- Multiple subtitle providers.

## 2. Subtitle providers

- OpenSubtitles (com, org), Podnapisi, Subscene, Addic7ed, TVSubtitles, YIFY, etc.
- Provider priority and enable/disable.
- Provider credentials/API keys.
- Search by hash, by filename, by title/year.
- Rate limiting.

## 3. File handling

- Subtitle folder options: alongside media file (recommended), relative path, absolute path.
- Naming: match video filename with language code suffix (.en.srt, .eng.srt, .en.forced.srt).
- Embedded subtitles parser: ffprobe (default, faster) or mediainfo (thorough).
- .strm file support (read URL, analyze embedded).
- Show only desired languages (hide others).
- Ignore embedded PGS/VobSub/ASS subtitles.

## 4. Processing

- Sub-Zero style content modifications (fix RTL, problematic devices).
- Custom post-processing scripts with variables: {directory}, {episode}, {episode_name}, {subtitles}, {subtitles_language}, language codes (2/3 letter, dot variants), {episode_language}, {score}, {subtitle_id}, {provider}, {uploader}, {release_info}, {series_id}, {episode_id}.
- Subtitle sync (audio/subtitle offset) optional.

## 5. Search scores

- Exact filename match, release name match, uploader reputation, provider verification, other quality indicators.
- Minimum score threshold.
- Upgrade scoring.

## 6. Upgrading

- Upgrade previously downloaded subtitles (periodic).
- Number of days to look back (1-30).
- Include manually downloaded/translated subtitles in upgrade searches.

## 7. UI and settings

- Wanted (missing subtitles) view.
- History of downloads.
- Blacklist.
- Settings: subtitles (files/search/processing), providers, Sonarr/Radarr connections, notifications.
- Multi-language UI.

## 8. onerarrt mapping

- src/media subtitle detection, sidecar naming. OpenSubtitles provider. Burn-in via ffmpeg in streaming. Embedded detection via ffprobe. Part of cross-cutting subtitles phase. No separate process; in-process.