# DECISIONS

| Date | Choice | Reason |
|---|---|---|
| 2026-12-03 | Single workspace, server crate at root + ui crate | One binary for server, separate wasm crate for UI |
| 2026-12-03 | sqlx + SQLite WAL, forward-only migrations | Disposable index, rebuild from disk |
| 2026-12-03 | axum 0.8 on tokio | Required by spec |
| 2026-12-03 | Config via config.toml + env secrets | Required by spec |
| 2026-12-03 | argon2 0.6 for passwords | Required by spec |
| 2026-12-03 | rust-embed for static assets | Required by spec |
| 2026-12-03 | Default bind 127.0.0.1:8096 | Required by spec |
| 2026-12-03 | UUID v5 for stable ids | Survive rebuild-index |
| 2026-12-03 | Incremental scan keyed on mtime+size | Performance on large trees |
| 2026-12-03 | ffprobe optional, graceful degradation | ffmpeg may be absent in dev |
| 2026-12-03 | Drop SABnzbd from download clients | User has nothing to test it against; qBittorrent only |
| 2026-12-05 | Remote access settings live in SQLite, edited from the UI; `[access]` in config.toml only seeds them | UI-first configuration, file as mirror. Loopback clients always bypass the allow-list and basic auth, so a bad setting is fixable locally |
| 2026-12-05 | `X-Forwarded-*` identity headers are trusted only from loopback or `trusted_proxies` | Otherwise any remote client could forge an admin |
| 2026-12-05 | The per-IP rate limit keys on the resolved client and never throttles loopback | One UI load is ~30 requests: a few reloads from the local user (or everyone behind a reverse proxy) hit the 300/min limit and got 429 on the app shell. Found by the browser e2e tests |
| 2026-12-05 | Browser e2e tests run headless Chrome on the CPU canvas fallback, one page per browser | rune rejects the software WebGPU adapter and paints on the CPU, which is deterministic for pixel comparisons; a second live WebGPU page hangs `newPage` |
