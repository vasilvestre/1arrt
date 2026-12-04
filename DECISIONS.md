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