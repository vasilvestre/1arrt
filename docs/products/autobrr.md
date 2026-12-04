# Autobrr — Feature Parity Notes

Product: Autobrr (download automation: IRC announces + RSS feeds + filtering + push to clients/*arr). Role in onerarrt: optional race/early-swarm automation; can be subset. onerarrt already has RSS sync; autobrr-style filtering is a possible enhancement.

## 1. Listening

- IRC announce channels: 100+ trackers with IRC announces; connect networks, channels, SSL, nick, auth (NickServ, Q, etc.).
- Feeds: Torznab, Newznab, RSS (generic), with cookie auth.
- Prowlarr integration for feed URLs (indexer IDs).
- Poll intervals (recommended 15-30 min for feeds).

## 2. Filtering

- Powerful but simple filter rules with RegEx.
- Criteria: resolution, source, codec, HDR, audio, release group, size bounds, seeders/leechers, freeleech/freeleech percent, categories, indexer, language, etc.
- Include/ignore terms, required/ignored regex.
- Priority per filter.
- Multiple filters per indexer.
- Filter groups / reusable.

## 3. Actions (push targets)

- qBittorrent (with re-announce, categories, rules, max active downloads).
- Deluge, rTorrent, Transmission, Porla, aria2.
- Sonarr/Radarr/Lidarr/Readarr/Whisparr/Sportarr (push release directly for early swarm).
- SABnzbd, NZBGet (usenet).
- Watch folder.
- Exec custom scripts.
- Webhook.

## 4. Releases

- Releases page: approved/rejected pushes per indexer with reason.
- Filter decision explainability ("why did it grab that?").

## 5. UI

- Dashboard with push stats and recent activity.
- Filters list with toggles, priorities, indexers.
- Mobile-friendly, dark mode.
- Multi-language (English, German, Czech, Spanish, French, Russian, Norwegian, Simplified Chinese).

## 6. Notifications

- Discord, Telegram, Pushover, Gotify, Shoutrrr, ntfy, Notifiarr, LunaSea, webhooks.

## 7. Settings

- IRC networks/channels.
- Feeds (enable/configure, categories fetch, force run, clear cache).
- Download clients.
- *arr connections.
- Auth: built-in, OIDC, forward auth, disabled (with acknowledgement).
- Base path/subfolder, reverse proxy.
- Metrics, profiling.
- Database: SQLite/PostgreSQL.

## 8. onerarrt mapping

- onerarrt already has RSS sync and indexer search; autobrr-style IRC announces and advanced filtering are optional future enhancements. Reuse same indexer/download-client traits. No separate process.