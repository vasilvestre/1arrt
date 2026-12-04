# Seerr (Overseerr / Jellyseerr) — Feature Parity Notes

Product: Seerr (merged Overseerr + Jellyseerr). Request management and media discovery for Jellyfin/Plex/Emby. onerarrt integrates directly with its own library (no separate app).

## 1. Media server integration

- Login with Jellyfin/Emby/Plex account; sync users.
- Sync library to show availability (movies/shows/mixed libraries).
- Supports Movies, Shows, Mixed libraries.
- Availability statuses: unknown, requestable, pending, processing, available, partially available (season-level).
- Watch data sync (watched state) optional.

## 2. Requests

- Request movie, series, season, episode.
- Individual season requests; "request more seasons".
- Request status flow: pending -> approved/declined -> processing -> available/failed.
- Auto-approve rules (per user/role/quota).
- Manual approval by moderators/admins.
- Retry failed requests.
- Delete request; request comments.
- Audit log of request actions.

## 3. Discovery

- Trending, popular, upcoming, top rated.
- By genre, studio, network, keyword.
- Search (TMDB-backed) with filters.
- Person pages (cast/crew) with filmography.
- Collections.
- Watch providers / where to watch.

## 4. Users and permissions

- Granular permission system (request, auto-approve, manage requests, view, etc.).
- Roles: admin, moderator, user.
- Quotas per user per period (movie/TV limits, request limits).
- User settings: notifications, language, theme.
- Import users from media server.
- Delete users (including large histories).
- Watchlist import from Jellyfin/Emby/Plex (direct DB read here).

## 5. Integrations (*arr)

- Sonarr/Radarr instances (multiple) with tags, quality profiles, root folders, path overrides.
- Override rules for requests (match conditions to pick instance/profile).
- Send approved requests to Sonarr/Radarr.
- Library sync to mark available.

## 6. Notifications

- Agents: email, Discord, Telegram, Slack, Pushbullet, Pushover, Gotify, LunaSea, webhook, web push (browser).
- Per-event triggers: request created/approved/declined/available/failed, issue, comment.
- User notification preferences.

## 7. Issues

- Issue reporting: video playback, audio, subtitles, other.
- Issue comments, status (open/resolved).
- Admin issue management.

## 8. Blocklist / watchlist

- Blocklist media (prevent requests).
- Watchlist (personal) and server-wide.

## 9. UI

- Mobile-friendly.
- Localization.
- Discovery sliders (configurable home page).
- Request management UI (approve/decline quickly).

## 10. onerarrt mapping

- src/api requests endpoints, migrations 0010_requests, 0012_audit. Availability derived from media_items. In-process *arr calls. Notifications internal bus.