# Jellyfin / Emby — Feature Parity Notes

Source products: Jellyfin (free, open source) and Emby (commercial). Both share the *arr-media-server* role: library scan, metadata, playback/transcode, users, Jellyfin REST API. onerarrt implements the Jellyfin-compatible subset plus Emby-compatible subset. Plugin runtime is deliberately excluded (compile-time features instead).

## 1. Library model

- Library types: Movies, TV Shows (Series/Season/Episode), Music, Music Videos, Books, Photos, Live TV/DVR (optional, out of V1), Mixed.
- Multiple libraries per server, per-library path(s), refresh schedule.
- Library scan: full scan, incremental (mtime/size), real-time watch (file system watcher), metadata refresh.
- Identify / manual match: search provider, pick candidate, apply metadata.
- Image selection: primary, backdrop, logo, thumb, banner; local and remote; multiple images per type.
- NFO read/write interoperability (Kodi-style NFO).
- Trickplay / preview thumbnails (BIF files or generated).
- Chapters (embedded + external EDL / XML) and intro/credits detection.
- Multiple versions of same movie/episode (quality variants).
- Multiple parts (split files) for movies/episodes.
- 3D video flags: hsbs, fsbs, htab, ftab, mvc (anaglyph not supported).
- Extras: trailers, behind-the-scenes, deleted scenes, scenes, interviews, featurettes, shorts, other; via folder or filename suffix.
- Theme media: theme.mp4/webm, theme-music/*, backdrops/*.
- Collections (box sets), playlists, genres, studios, networks, tags, people (actors/directors/writers).
- Series specials (Season 00) handling, dated shows, anime absolute numbering.
- Music: artists, albums, tracks, music videos; MusicBrainz IDs; lyrics.
- Books: authors, series, editions (out of V1 maybe).

## 2. Metadata providers

- Movies: TMDB (primary), IMDb, TheTVDB (for collections), OMDb, fanart.tv, OpenSubtitles.
- TV: TheTVDB (primary), TMDB, IMDb, fanart.tv.
- Music: MusicBrainz, AudioDB, fanart.tv, Last.fm.
- Images: TMDB, TVDB, fanart.tv, local files, embedded (media).
- Metadata fields: title, original title, sort title, overview, tagline, genres, studios, people with roles, release date, runtime, community rating, critic rating, MPAA/certification, country, language, IMDB/TMDB/TVDB IDs, collection.
- Refresh policies: never, on scan, periodic; replace existing vs merge; per-field locks.
- Local metadata priority option.

## 3. Images

- Types: Primary (poster), Backdrop, Logo, Thumb, Banner, Disc, Box, Screenshot, Menu, Chapter, Profile.
- On-disk cache with resized variants (width-based).
- Remote fetch with retry; placeholder fallback.
- Immutable cache headers; ETag support.
- Image processing: resize, crop, format conversion.

## 4. Playback

- Direct play (container/codec compatible).
- Direct stream (remux to fMP4/HLS without re-encode).
- Transcode: H.264/H.265/AV1, AAC/AC3/EAC3/Opus, etc.
- Protocols: HLS fMP4 (primary), DASH (optional), progressive HTTP.
- Hardware acceleration: VAAPI, QSV (Intel), NVENC/NVDEC (NVIDIA), VideoToolbox (macOS), AMF (AMD), Rockchip/Mali (optional).
- Remote GPU dispatch (optional): the `rrffmpeg` feature plus `ONERARRT_FFMPEG=rrffmpeg` sends transcodes and encoder probes to a worker over SSH. rrffmpeg keeps the worker list and path maps in its own config.
- Software fallback (libx264/libx265).
- Tone mapping (HDR to SDR), subtitle burn-in.
- Audio track selection, subtitle track selection (embedded + external).
- Quality/bitrate selection (Auto, 1080p, 720p, etc., original).
- Resume positions (per user per item).
- Watched state, favorites, ratings.
- Playback reporting (position, paused, stopped) to update state.
- Sessions: active sessions list, remote control (play/pause/seek/volume), "play on" another device.
- Transcode throttling, segment cleanup, no buffering entire output.
- External players support (via API).
- Trickplay sprites for seek preview.

## 5. Users and security

- Local users: username, password (argon2/bcrypt), avatar, policy.
- Roles: administrator, allow media playback, allow downloads, allow subtitle management, allow deletion, allow configuration, etc.
- Libraries per user (access control).
- Parental controls: max rating, blocked tags/items, schedule.
- Password reset (admin + self), Quick Connect (device pairing code).
- API keys per user/device.
- Authentication methods: forms (cookie), API key header, reverse-proxy header (X-Forwarded-User etc.), OIDC (optional).
- Activity log, device management (sessions, revoke).
- Rate limiting and lockout on failed logins.
- Quick Connect: 6-digit code, device authorization flow.

## 6. Clients and protocol (Jellyfin REST + WebSocket)

- Endpoints: /System/Info, /Users/AuthenticateByName, /Items, /Videos/{id}/master.m3u8, Images, PlaybackInfo, Sessions, etc.
- WebSocket: /socket (session events, playback, library changes).
- Emby-compatible subset (Emby clients work).
- DLNA (optional, out of V1).
- Sync/download for offline (optional).

## 7. Live TV & DVR (optional, out of V1)

- Tuners (HDHomeRun, etc.), channel guide, recording rules, series recordings.

## 8. Admin features

- Dashboard: server info, activity, scheduled tasks.
- Scheduled tasks: library scan, metadata refresh, image cache cleanup, backup, etc.
- Plugins: deliberately not implemented; compile-time features instead.
- Backup/restore of metadata DB.
- Hardware detection and encoder capability reporting (/System/Info/MediaInfo or similar).
- Logs with levels.
- Network: published server URL, remote access, HTTPS.
- Transcoding settings: thread count, quality, hardware accel selection, fallback.
- Subtitle settings: download, burn-in, font.
- Trickplay settings.

## 9. Cross-cutting

- Multi-language UI and metadata.
- Notifications/webhooks (playback events, new media).
- Search across all media types (full-text).
- Keyboard shortcuts and accessibility (client-side).

## 10. onerarrt mapping

- Jellyfin adapter routers live in src/jellyfin/. Domain services shared via Arc<DomainServices>. Playback via src/streaming/. Metadata via src/media/. Users/auth via src/auth/. Images cached on disk. Plugin runtime excluded.