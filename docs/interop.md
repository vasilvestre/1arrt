# Interoperability and Replacement Design

How onerarrt works with existing products and replaces parts of them. One Rust process, one SQLite index, one config, one binary. No cross-process RPC between internal components.

## 1. Design goals

- Replace Sonarr, Radarr, Lidarr, Prowlarr, Bazarr, Overseerr/Jellyseerr and Jellyfin/Emby with one process.
- Keep the external contracts that clients and tools depend on (Jellyfin REST API, *arr REST API, Prowlarr API, Seerr API).
- Reuse external services that are not worth reimplementing: qBittorrent, indexers (Torznab/Newznab), metadata providers (TMDB/TVDB/IMDb/MusicBrainz), FlareSolverr.
- Allow gradual migration: run alongside existing apps, import their state, then cut over.

## 2. What we replace vs what we keep external

| Capability | Replaced in-process | Kept external |
|---|---|---|
| Library scan and catalog | yes (src/media) | - |
| Metadata and images | yes (src/media, providers) | TMDB/TVDB/etc. over HTTP |
| Naming and import | yes (src/naming, src/import) | - |
| Quality profiles and scoring | yes (src/quality) | TRaSH guide templates (optional sync) |
| Release search and RSS | yes (src/indexers, src/rss) | indexer endpoints (Torznab) |
| Download client control | adapter (src/download) | qBittorrent process |
| Playback and transcode | yes (src/streaming) | ffmpeg binary, or rrffmpeg for a remote GPU worker |
| Requests and discovery | yes (src/api) | TMDB for discovery |
| Subtitles | yes (src/media) | OpenSubtitles provider |
| Users and auth | yes (src/auth) | reverse proxy / OIDC (optional) |
| Web UI | yes (ui/, rust-embed) | - |

Rule: if a capability needs a long-running external process with its own state (qBittorrent, ffmpeg), keep it external and talk to it over its API. Everything else lives in-process.

Reverse proxy deployments (Settings > Remote access, `src/web/access/`): `trusted_proxies` feeds the real header-trust check in `src/web/access/guard.rs` — only a request whose direct peer matches one of these CIDRs gets its `X-Forwarded-For` believed, so identity headers from an untrusted hop are ignored. `base_url` stores the sub-path to mount under (`/onerarrt` behind a proxy that forwards paths unchanged); it is read once at startup, so a saved change needs a restart, the same as `config.toml`'s `url_base`. `enable_remote_access` is a UI-only flag: there is no bind-address or network gate tied to it, it just lets the UI and remote clients show whether the operator believes this instance is reachable from outside the LAN; `listen` is what actually controls which interfaces are bound.

## 3. Coexistence modes

### 3.1 Full replacement (target)

onerarrt is the only media app. Jellyfin clients, *arr scripts and Seerr users point at onerarrt. External: qBittorrent, indexers, metadata providers.

### 3.2 Hybrid (transition)

onerarrt runs alongside an existing Sonarr/Radarr/Jellyfin. Uses:
- Indexer proxy mode: onerarrt exposes Torznab endpoints (Prowlarr-style) for the legacy apps to reuse, so indexers are defined once.
- Download client reuse: both apps point at the same qBittorrent instance; onerarrt uses categories/tags to avoid collisions.
- Library read-only import: onerarrt scans the same media roots and builds its own index; legacy apps keep theirs.

### 3.3 Migration

Import from existing apps into onerarrt's SQLite:

- Series/movies/episodes: **implemented** for Sonarr/Radarr JSON exports and for their SQLite databases. Radarr titles and years come from `MovieMetadata` through `Movies.MovieMetadataId`. Run `onerarrt import-legacy --source sonarr --file sonarr.db`. The importer opens the legacy database read-only.
- Quality profiles and custom formats: **implemented** for JSON exports and SQLite. The importer resolves Servarr numeric quality ids through `QualityDefinitions`, respects each entry's `allowed` flag, maps the result to `480p`, `576p`, `720p`, `1080p` and `2160p`, and prefixes profile names with the source app so Sonarr and Radarr profiles with the same name both survive. SQLite custom formats bring names; scores are per profile in Servarr and are not imported.
- Indexers: **implemented** for Prowlarr JSON exports and SQLite (`--source prowlarr`), with their API keys. An indexer with no stored base URL is counted as skipped in the import summary. Ad-hoc indexers also work through the API.
- Download clients: **implemented** for Sonarr/Radarr SQLite. qBittorrent, Transmission, Deluge, SABnzbd (its API key) and NZBGet come with their URL, credentials and the app's category, named `Sonarr: <name>` or `Radarr: <name>`. Other kinds are counted as skipped.
- Library folders: **implemented** for Sonarr/Radarr SQLite. The first root folder becomes the TV or movie library unless one is already set.
- TMDB key: **implemented** from Jellyfin's TMDb plugin configuration (`--source jellyfin --file plugins/configurations/Jellyfin.Plugin.Tmdb.xml`). It is stored where Settings saves the key. An empty key (Jellyfin's built-in one) is skipped.
- Not imported: Seerr requests (its database keeps TMDB ids without titles) and Bazarr settings (onerarrt's OpenSubtitles provider takes an API key, Bazarr keeps a login).
- Users: **implemented** for Jellyfin SQLite (`--source jellyfin`). Passwords cannot be migrated, so imported users must reset their password or use OIDC.
- Watched state and resume positions: **implemented** for Jellyfin SQLite. The importer matches legacy paths to catalog paths and keeps the furthest resume position and the watched flag.
- NFO files: **implemented**. The scanner reads existing NFO files for metadata.

`import-legacy` writes inside one transaction and opens legacy databases read-only, so it never modifies them. It prints a JSON summary with `--json`:

```bash
onerarrt import-legacy --source radarr --file radarr.db --json
```

For development, `scripts/dev-seed.sh` imports every file found in `~/.config/onerarrt-dev/legacy/` (`sonarr.db`, `radarr.db`, `prowlarr.db`, `jellyfin.db`, `library.db`, `Jellyfin.Plugin.Tmdb.xml`) into the worktree's `onerarrt.db`. The data stays outside the repository and every worktree can be seeded from it.

## 4. API compatibility layers

onerarrt exposes adapter routers over the same domain services. Internal components never call these HTTP endpoints; they call `Arc<DomainServices>` directly.

### 4.1 Jellyfin/Emby adapter (src/jellyfin)

- REST endpoints: `/System/Info`, `/Users/AuthenticateByName`, `/Items`, `/Videos/{id}/master.m3u8`, images, sessions, playback reporting. `/System/Info` reports `12.4.0` so clients do not show an update alert; override with `ONERARRT_JELLYFIN_VERSION`.
- WebSocket: `/socket` for session and library events.
- SSE: `/api/v1/events` for the web UI (`server`, `scan`, `library` events; see README, API section).
- Emby-compatible subset for Emby clients.
- SyncPlay (group watch): `/SyncPlay/New`, `/SyncPlay/Join`, `/SyncPlay/Leave`, `/SyncPlay/List`, `/SyncPlay/{id}`, `/SyncPlay/Stop`, `/SyncPlay/Pause`, `/SyncPlay/Unpause`, `/SyncPlay/Seek`, `/SyncPlay/Ping`, `/SyncPlay/Ready`, `/SyncPlay/Buffering`, `/SyncPlay/SetIgnoreWait`, `/SyncPlay/SetNewQueue`, `/SyncPlay/Queue`, `/SyncPlay/NextItem`, `/SyncPlay/PreviousItem`, `/SyncPlay/SetPlaylistItem`, `/SyncPlay/RemoveFromPlaylist`, `/SyncPlay/MovePlaylistItem`, `/SyncPlay/SetRepeatMode`, `/SyncPlay/SetShuffleMode`. State lives in `sync_play_groups` (playback position, pause state, playing index, repeat and shuffle modes, group-wait deadline), `sync_play_group_members` (session, user name, heartbeat, buffering and ignore-wait flags, measured latency) and `sync_play_queue_items` (shared play queue). Outbound messages use Jellyfin's `SyncPlayGroupUpdate` and `SyncPlayCommand` types on the `tokio::sync::broadcast` bus behind `/socket`; each message names the session that must receive it, so a group never sees another. Group wait: a member that reports `Buffering` holds the group in Jellyfin's `Waiting` state until every member reports `Ready` or 30 seconds pass, and the held `Unpause` is released then; `SetIgnoreWait` keeps a member out of that wait. `Ping` records the latency each client measures and `SyncPlayCommand.When` sits that far ahead of `EmittedAt`. A queued item that is not in the library is refused with `LibraryAccessDenied`. The caller's session is its auth token, as in Jellyfin, with a body `SessionId` accepted for unauthenticated callers; a `/socket` client claims its session with `?api_key=<token>`. Membership ends on socket close, token revoke, `/Sessions/Logout`, or 15 minutes of silence. Behind the `syncplay` feature flag (implies `platform`).
  Limits, visible to a client: no group-wait negotiation (`Ready`/`Buffering`/`Ping` are accepted and keep the caller's presence fresh, but the group never enters Jellyfin's `Waiting` state, so nobody is held back while another member buffers) and no per-session routing (one bus, so an update Jellyfin sends to one session reaches every socket; clients filter on `GroupId`). Presence is a 15 minute heartbeat rather than a session-end event. Two Jellyfin logins and one WebSocket drive all of it in `e2e/playwright/syncplay.spec.ts`; the currently reported `/Users/AuthenticateByName` also records the login name in `users`, so `Participants` carries names. See `docs/parity-progress.md` gap 10.
- Goal: Jellyfin/Emby clients (web, mobile, TV) work unchanged. Status: the adapter contract is tested. No real client has been run yet, so the client matrix is blocked.
- Admin-side session/device revocation. **Missing**: only self-logout (`session_logout`, `src/jellyfin/mod.rs`) and playback `session_stop` (`src/api/playback.rs`) exist; an admin cannot force-revoke a *different* user's session. Design: `DELETE /api/v1/sessions/{id}` requiring an admin role, invalidating the session's auth token and pushing a `ForceLogout` message over the existing `/socket` WebSocket if the session is live. No new feature flag: this is a small addition to the existing `auth` module, part of the default build.

### 4.2 *arr adapter (src/api)

- Sonarr/Radarr-compatible endpoints for scripts and tools that expect them: series/movies, queue, history, calendar, wanted, commands.
- Prowlarr-compatible indexer endpoints for indexer management and search.
- Seerr-compatible request endpoints.

### 4.3 Webhooks and notifications

- Outbound webhooks (Discord, Telegram, email, ntfy, etc.) for events: grab, import, failure, request, playback. Implemented in `src/web/notifications.rs`.
- Inbound webhooks for download client completion. `POST /api/v1/webhooks/download/{client_id}` (`client_id` is the download client's configured `name`), authenticated with a per-client token issued once, in the response, when the client is added (never echoed back on later reads), triggers the exact same import-scan path (`crate::download::pipeline::import_completed`) the poller calls. Behind the `webhooks_in` feature flag (implies `arr`), so a build that only polls does not carry the extra route and token storage.

### 4.4 Plugin system (small example)

Jellyfin/Emby's value for many users is its plugin ecosystem (alternate metadata providers, subtitle sources, notification agents). onerarrt has none of that breadth: `media`/`arr`/`platform` are compile-time Cargo features, not a way to add code without rebuilding. The `plugins` feature flag (implies `platform`) adds one narrow kind, a notification formatter, so a trimmed build pays nothing for it.

Implemented in `src/plugins/mod.rs` (host) and `src/api/plugins.rs` (endpoints).

Smallest useful shape, to keep the surface narrow:

- A plugin is a WASM module (via `wasmtime`, already sandboxed, no new process, no FFI risk) implementing one narrow trait per kind, e.g. a notification formatter:

  ```rust
  // domain trait a plugin fulfills; host stays the only caller
  trait NotificationFormatter {
      fn format(&self, event: &NotificationEvent) -> String;
  }
  ```

- The host loads `.wasm` files from `ONERARRT_PLUGINS_DIR` (default `plugins/`) at startup, each exporting `memory`, `alloc(size) -> ptr` and `format(ptr, len) -> (out_ptr << 32) | out_len`; no plugin calls back into the host (no network, no filesystem) for v1. A module that fails to load is listed with its error and skipped, not a startup failure.
- One example plugin ships as a test fixture (`tests/plugins.rs`, compiled from WAT): a formatter that prefixes the event JSON, standing in for a one-line Markdown chat string. When a target has a plugin set, `src/web/notifications.rs` sends `{"text": ...}`; on a plugin error it falls back to the default body.
- Admin surface: `GET/POST /api/v1/plugins` lists loaded plugins and the notification targets, and assigns a plugin per target (`plugin: null` disables it); no marketplace, no auto-update, no permissions model beyond "loaded or not" in v1.
- Explicitly out of this small example: metadata-provider plugins and subtitle-provider plugins (larger trait surface, deserve their own design once the notification-formatter shape proves out).


## 5. In-process architecture

- Single process, single SQLite database (WAL), single config.
- `Arc<DomainServices>` shared by API, Jellyfin adapter, scheduler, importer.
- `tokio::sync::broadcast` for events (scan finished, grab, import, play state).
- Watch channels for live queue and session state.
- No serialization between internal components.
- Database is the durable event log; in-memory state is derived.

Feature flags (Cargo): `media`, `arr`, `platform`, `rrffmpeg`, `plugins`, `webhooks_in`, `syncplay`. Trim builds with `--no-default-features`. The optional `rrffmpeg` flag keeps remote GPU dispatch out of builds that do not need it; set `ONERARRT_FFMPEG=rrffmpeg` at runtime to route transcodes and encoder probes through [rrffmpeg](https://github.com/vasilvestre/rrffmpeg). The optional `plugins` flag (implies `platform`) adds the WASM notification-formatter host and its `/api/v1/plugins` endpoints (§4.4). The optional `webhooks_in` flag (implies `arr`) adds the inbound download-completion webhook route and its per-client token storage described in 4.3. The optional `syncplay` flag (implies `platform`) adds the SyncPlay group-watch endpoints described in §4.1.

## 6. Replacing features across products

Because one app owns everything, some features collapse:

- Indexer sync (Prowlarr -> apps): becomes an in-memory update to the shared catalog. No HTTP, no API keys between apps.
- App-to-app requests (Seerr -> Sonarr/Radarr): direct function calls to the release pipeline.
- Subtitles (Bazarr): reads the same library index; no separate process or polling Sonarr/Radarr APIs.
- Playback state (Jellyfin) feeds availability (Seerr) directly.
- Quality profiles (Configarr/TRaSH): built-in templates updated by a scheduled task, not a separate container.

## 7. Migration and import plan

1. Read existing configs and databases (read-only) from Sonarr/Radarr/Prowlarr/Jellyfin. Status: JSON exports and read-only SQLite for Sonarr, Radarr, Prowlarr and Jellyfin.
2. Map entities to onerarrt domain types. Status: series, movies, indexers, quality profiles, custom formats, users and watched state map today.
3. Write to SQLite in a transaction; keep a backup of originals. Status: importers write rows in one pass. Back up before you import.
4. Re-scan media roots to reconcile paths and metadata. Status: available through the scan task and `POST /api/v1/scan`.
5. Verify counts (series, movies, episodes, indexers, users) before cutover. Status: the importer reports item, indexer, profile, custom format, user and watched counts.
6. Switch clients to onerarrt endpoints; keep legacy apps read-only for a grace period.

## 8. Testing and verification

- Unit tests for naming, scoring, import safety, matching.
- Wiremock tests for indexers and download clients.
- Playwright end-to-end tests (UI and API) in `e2e/playwright/`. `./scripts/playwright-smoke.sh` starts its own server, so no live server is needed. They need Node, Chrome and ffmpeg, so `./check.sh` does not run them.
- Jellyfin client compatibility matrix (docs/jellyfin-compat.md). The protocol matrix is current; the client rows are blocked until a real client runs.
- Benchmark: 20k files scan under 60s, idle RSS under 120MB.
- Hardware encode test: `cargo test --test playback_hls hardware_encoder_writes_playlist_when_available -- --ignored`. It runs a real HLS transcode and is excluded from the default suite to avoid GPU contention.

## 9. Open questions

- Whether to implement Live TV/DVR (out of V1).
- Whether to support books/Readarr (out of V1).
- Plugin system: notification formatters only (WASM, `plugins` feature); metadata/subtitle plugin kinds are open.

## Next

Review this design, then implement the adapter routers and migration importers per PLAN.md phases. Run `./check.sh` before reporting completion.