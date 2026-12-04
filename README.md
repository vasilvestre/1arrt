# onerarrt

One Rust process that replaces Sonarr, Radarr, Lidarr, Prowlarr, Bazarr, Overseerr/Jellyseerr and Jellyfin/Emby. One SQLite index, one config, one binary, bundled ffmpeg.

## Build

```bash
cargo build --release
./check.sh
```

## Run

```bash
cp config.example.toml config.toml
# edit roots, qBittorrent, TMDB key
./target/release/onerarrt serve
```

Open `http://127.0.0.1:8096/`.

## Configure

- `[roots]`: movies, tv, anime, music, trash.
- `[downloads.qbittorrent]`: url, username, password. Use `ONERARRT_QBIT_PASSWORD`.
- TMDB: `ONERARRT_TMDB_API_KEY` or `tmdb_api_key` in config. v3 keys and v4 JWT both work.
- Indexers: Settings screen, or `POST /api/v1/indexers` with `{name,kind,url,api_key}` where kind is `torznab`, `newznab` or `prowlarr`.

## Commands

```bash
onerarrt serve          # HTTP server
onerarrt scan           # incremental scan
onerarrt rebuild-index  # rebuild catalog from disk
onerarrt migrate        # run migrations
onerarrt backup --out DIR
onerarrt restore --from FILE
onerarrt doctor --json
onerarrt config print --json
onerarrt routes
onerarrt db --sql "SELECT ..." --json
onerarrt mcp serve
```

## API

- JSON: `/api/v1/*` (indexers, search, downloads, requests, metadata, confirmations, profiles).
- Jellyfin-compatible: `/System/Info`, `/Users/AuthenticateByName`, `/Items`, `/Videos/{id}/master.m3u8`, and the rest under `/`.
- Health: `/healthz`, `/readyz`. Metrics: `/metrics`.

## Hardlinks and WSL

Hardlinks only work when the source and destination are on the same filesystem.

- Keep both the download client's data and the media roots on the same filesystem.
- In WSL2, that means keeping media under the WSL ext4 disk (for example `/home/$USER/media`), not under `/mnt/c`.
- If qBittorrent runs on the Windows host, its files live on NTFS; onerarrt falls back to an atomic copy and logs a warning. To keep seeding, run qBittorrent inside WSL or use a shared ext4 volume.

## Tests

```bash
cargo test
```

151+ tests cover scan/rebuild, naming golden cases, import safety, indexers, quality scoring, downloads, playback, Jellyfin, metadata, matching, requests, backup and metrics.


## Feature flags

Build only what you need. Default features enable everything.

```bash
# Media library and playback only
cargo build --release --no-default-features --features media

# *arr release pipeline (implies media)
cargo build --release --no-default-features --features arr

# Media-platform adapter (Jellyfin/Emby, implies media)
cargo build --release --no-default-features --features platform
```

At runtime, limit a full build with `ONERARRT_FEATURES` or `--features`:

```bash
ONERARRT_FEATURES=media ./target/release/onerarrt serve
./target/release/onerarrt serve --features media
```
