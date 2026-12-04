# PLAN

## Module tree

```
src/
  main.rs        CLI (clap): serve, scan, rebuild-index, migrate
  config.rs      config.toml + env secrets
  db/            sqlx pool, embedded migrations, repos
  domain/        pure types, traits (MetadataProvider, DownloadClient, etc.)
  media/         scan, ffprobe, metadata, matching
  naming/        template engine + sanitizing (pure)
  import/        atomic transfer, hardlink, trash
  indexers/      trait + Torznab/Newznab
  quality/       profiles, custom formats, scoring
  download/      trait + qBittorrent/SABnzbd
  streaming/     direct/HLS, ffmpeg sessions
  auth/          users, sessions, CSRF, API keys
  api/           /api/v1 routers
  jellyfin/      Jellyfin-compatible routers
  ui/            (placeholder, Rune lands M7)
  web/           rust-embed asset serving
```

## Initial SQL schema (M1)

- media_items(id, kind, title, year, path, size, mtime, content_hash, metadata_json, created_at, updated_at)
- scan_runs(id, started_at, finished_at, files_seen, files_changed, status)
- settings(key, value)

## Dependencies

See Cargo.toml. Key: axum 0.8, tokio 1, sqlx 0.9 (sqlite), tracing 0.1, serde/toml, argon2 0.6, rust-embed 8, clap 4.

## Top risks

1. Rune wasm build integration and vendor patches.
2. ffmpeg availability and process cleanup.
3. Jellyfin API surface breadth.
4. Performance on 20k files (incremental scan).
5. Data safety (no overwrite, trash, hardlink fallback).

## Rune integration plan

- ui/ crate as cdylib+rlib, built via scripts/web-build.sh.
- Output embedded with rust-embed, served by axum with correct MIME.
- Golden PNG tests + Playwright smoke in M7.