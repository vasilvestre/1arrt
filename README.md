# onerarrt

One Rust process that replaces Sonarr, Radarr, Lidarr, Prowlarr, Bazarr, Overseerr/Jellyseerr and Jellyfin/Emby. One SQLite index, one config, one binary, bundled ffmpeg.

## Build

```bash
cargo build --release
./check.sh
```

`./check.sh` keeps its artifacts in `target/hot` (or `$CARGO_TARGET_DIR`), so it does not invalidate the
normal `target/debug` build. It runs [forge](https://github.com/0xtlt/forge) in place of `cargo`
and uses `cargo-nextest` when installed, falling back to `cargo test`. Without `forge` on `PATH`,
run the same commands with `cargo` by hand.

## Releases

Tags starting with `v` build release artifacts on GitHub Actions. The tag must
match the version in `Cargo.toml`.

```bash
git tag v0.1.0
git push origin v0.1.0
```

The release contains:

**Server** (`onerarrt-<version>-<target>`):

- Linux on x86-64 and ARM64, linked with glibc and with musl.
- macOS on Intel and Apple silicon.
- Windows on x86-64.

Each platform ships two server archives:

- `onerarrt-<version>-<target>` is the media build. It has the library, the
  player, transcoding, DLNA and the Jellyfin/Emby API.
- `onerarrt-full-<version>-<target>` adds release search, indexers, download
  clients and requests.

The media build leaves the *arr routes out. The UI reads `/api/v1/capabilities`
and hides the screens whose routes are missing. Fill its library with an
existing *arr stack or by hand, then run `onerarrt scan`.

Each server archive holds the `onerarrt` binary, `config.example.toml` and the README.
Install `ffmpeg` on `PATH` before you run the binary.

**Native client** (`onerarrt-ui-<version>-<target>`, see [Development](#development)):

- Desktop: Linux (x86-64), macOS (Intel and Apple silicon), Windows (x86-64).
- Android: `onerarrt-ui-<version>-<abi>.apk` for `arm64-v8a` and `x86_64`, debug-signed only
  (sideload it; it is not a Play Store release). Rune maps D-pad and remote keys, but the UI
  marks no control focusable yet, so the app is not usable with a remote control on Android TV
  or Fire TV. The APK also has no Leanback launcher entry: start it over `adb`.
- `SHA256SUMS` covers every archive and APK.

## Run

```bash
cp config.example.toml config.toml
# edit roots, qBittorrent, TMDB key
./target/release/onerarrt serve
```

Open `http://127.0.0.1:8096/`.

## Demo and showcase

`scripts/demo.sh` runs a server anyone can open: a throwaway library with public-domain films and a TV series and, when `ONERARRT_TMDB_API_KEY` is set, real posters and synopses. It downloads the media once (about 5 GB), scans it, and serves.

```bash
ONERARRT_TMDB_API_KEY=... scripts/demo.sh
# Demo on http://127.0.0.1:8097/
```

- Settings shows the TMDB key as read-only and refuses any change, so a visitor cannot replace the demo's key. The guard is the environment variable alone: unset it and the page edits the key again.
- The library is listed in `scripts/demo-media.tsv`: eight public-domain films (Nosferatu, The General, Sherlock Jr., Detour, Safety Last!, Metropolis, Night of the Living Dead, The Cabinet of Dr. Caligari) and the first six episodes of the 1954 Sherlock Holmes TV series. The files come from archive.org. Add a path and a URL to the file to change the demo library.
- `DEMO_BIND` picks the address (default `127.0.0.1:8097`); `DEMO_DIR` holds the database and media (default `.demo`, git-ignored). Binding a public address exposes the library to writes, so keep it behind your own proxy and access rules.

`scripts/gallery-web.sh` builds the component gallery for the web and copies the film beside the page, so the watch story plays it:

```bash
scripts/gallery-web.sh            # target/gallery-web
python3 -m http.server 8000 -d target/gallery-web
```

## Configure

- `[roots]`: movies, tv, anime, music, trash.
- `[downloads.qbittorrent]`: url, username, password. Use `ONERARRT_QBIT_PASSWORD`.
- TMDB: `ONERARRT_TMDB_API_KEY` or `tmdb_api_key` in config. v3 keys and v4 JWT both work.
- Indexers: Settings screen, or `POST /api/v1/indexers` with `{name,kind,url,api_key}` where kind is `torznab`, `newznab` or `prowlarr`.
- Remote GPU: build with `--features rrffmpeg`, install [rrffmpeg](https://github.com/vasilvestre/rrffmpeg) on the server, and set `ONERARRT_FFMPEG=rrffmpeg`. rrffmpeg reads its own config for workers and path maps.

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
- Events: `GET /api/v1/events` is a Server-Sent Events stream (the web UI uses it; `curl -N` works too). Each connection starts with `event: server` and `{"instance": "..."}`, an id that changes whenever the process restarts, so clients notice a restart when they reconnect. `event: scan` carries scan progress (`files_seen`, `files_changed`, `status`, `message`). `event: library` means a scan ended or events were missed: refetch `/api/v1/items`. Needs the `media` feature.

## Remote access

By default the server listens on `127.0.0.1:8096` only. Open **Settings > Remote access** to change it; changes apply immediately and are stored in the database.

| Goal | Listen on | Allowed IPs |
|---|---|---|
| This machine | `127.0.0.1:8096` | none |
| LAN / WLAN | `0.0.0.0:8096` or the LAN IP | `192.168.1.0/24` (your subnet) |
| Tailscale / NetBird | the `100.x` interface IP (shown in the card) | `100.64.0.0/10` |
| Behind a reverse proxy | `127.0.0.1:8096` | add the proxy to *Trusted proxies* |

Listening beyond localhost requires an IP allow-list, basic auth, or both. Basic auth covers the UI and `/api/v1`; health probes, DLNA and Jellyfin app routes are exempt (the allow-list still applies). Basic auth is not encrypted: use it over a VPN or behind a TLS proxy.

Connections from the machine itself are never blocked, so a wrong setting can be fixed locally. `[access]` in `config.toml` (see `config.example.toml`) only seeds a fresh install and is what **Reset** returns to. API: `GET/POST /api/v1/settings/access`.

### Under a sub-path

To serve at `https://host/onerarrt/` (common on seedboxes), set `url_base = "/onerarrt"` at the top of `config.toml` and restart. The proxy forwards the path unchanged; `/onerarrt` redirects to `/onerarrt/`. Turn response buffering off so live events and video stream through.

nginx:

```nginx
location /onerarrt/ {
    proxy_pass http://127.0.0.1:8096;
    proxy_http_version 1.1;
    proxy_buffering off;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
}
```

lighttpd:

```lighttpd
server.modules += ("mod_proxy")
server.stream-response-body = 2
$HTTP["url"] =~ "^/onerarrt(/|$)" {
    proxy.server = ("" => (("host" => "127.0.0.1", "port" => 8096)))
}
```

## Playback

The web player chooses direct play when the browser supports the file container and codecs, and HLS when it does not.

- The player exposes quality (`auto`, `source`, `1080p`, `720p`, `480p`, `360p`) and transcode effort (`fast`, `balanced`, `quality`).
- `GET /api/v1/items/{id}/playback-info` returns the decision, stream URLs and the resume position.
- `GET /api/v1/items/{id}/stream` serves the original file with HTTP Range support.
- `GET /api/v1/items/{id}/master.m3u8` starts an fMP4 HLS transcode and returns the playlist.
- `GET /api/v1/items/{id}/transcode-status` reports the encoded seconds; pass `?position=<seconds>` to feed the pacing playhead.

The web player feeds complete fMP4 segments into a MediaSource, so it does not depend on the browser's native HLS support. ffmpeg pauses with `SIGSTOP` once it is 60 seconds ahead of the reported playhead and resumes when the lead falls below 30 seconds. Segments older than `ONERARRT_HLS_RETENTION_SECONDS` (default 600) are deleted, and `ONERARRT_HLS_REMOVE_ON_READ=1` also deletes a segment after it has been served. Deleted segments cannot be replayed by a client that is behind the window; a new player starts a new transcode from zero.

## Hardlinks and WSL

Hardlinks only work when the source and destination are on the same filesystem.

- Keep both the download client's data and the media roots on the same filesystem.
- In WSL2, that means keeping media under the WSL ext4 disk (for example `/home/$USER/media`), not under `/mnt/c`.
- If qBittorrent runs on the Windows host, its files live on NTFS; onerarrt falls back to an atomic copy and logs a warning. To keep seeding, run qBittorrent inside WSL or use a shared ext4 volume.

## Development

Native UI hot reload (requires `dx` 0.7.10, see `rune doctor`):

```bash
rune dev
```

Web assets (wasm) build and watch:

```bash
scripts/web-build.sh onerarrt-ui --dev --watch
# serve the folder in another terminal
python3 -m http.server 8000 -d target/web
```

Run the server against the built assets:

```bash
cargo run -- serve
```

Native desktop client (talks to a remote server, see `ui/src/screens/system_views/login.rs`):

```bash
cargo run -p onerarrt-ui --bin onerarrt-ui
```

### Android

The native client also runs on Android through Rune's own Android backend (no Dioxus, no
Gradle). Build a debug-signed APK with the Android SDK (platform, build-tools: `aapt2`, `d8`,
`zipalign`, `apksigner`), the NDK, and `kotlinc` on `PATH`:

```bash
scripts/android-build.sh                 # arm64-v8a, into dist/
scripts/android-build.sh --abi x86_64 --install   # emulator, then adb install + launch
```

The manifest is `ui/android/AndroidManifest.xml`; Rune's Kotlin host
(`dev.rune.RuneActivity`) is compiled straight from the pinned `rune` checkout, so nothing of
it is vendored here. The release workflow builds and ships both ABIs; it is debug-signed only,
not a Play Store release.

### Dev server

`scripts/deploy-dev.sh` builds the current checkout as a static musl binary and runs it on the
dev server (janus) as the `onerarrt-dev` system account, on `127.0.0.1:8101` behind the proxy.
It restarts the service and puts the previous binary back if `/readyz` does not answer.
`--setup` does the first install: account, hardened systemd unit, ffmpeg, a small generated
test library and a basic-auth login, kept root-only in `/etc/onerarrt-dev/basic-auth`.
Override `ONERARRT_DEV_HOST`, `ONERARRT_DEV_PORT` or `ONERARRT_DEV_URL_BASE` as needed.

```bash
scripts/deploy-dev.sh
```

### Showcase site and component gallery

The site (`site/`) is a Next.js static export served by Caddy from `/srv/onearrt-site`; the
component gallery sits beside it at `/gallery-app`.

CI publishes the gallery on every push to main: the `web` job builds it and uploads
`gallery-app-<sha>.tar.gz` to the rolling `dev` release, without waiting for the platform
builds. `scripts/gallery-pull.sh` runs on janus from a systemd timer, copies the newest
gallery asset into `/srv/onearrt-site/gallery-app` and skips the film, so a push reaches the
public site within the interval and CI holds no SSH key.

```bash
# once, on janus, as root
scripts/gallery-pull.sh --install
# then, after any push to main
systemctl start onerarrt-gallery-pull.service
systemctl list-timers onerarrt-gallery-pull.timer
```

`scripts/deploy-site.sh` still publishes the whole site by hand. It rebuilds the gallery from
your checkout, so a manual site deploy replaces the pulled one with your local build.
`scripts/deploy-demo.sh` and `scripts/deploy-dev.sh` update the running servers the same way.

### Real data in every worktree

Keep copies of the other apps' data outside the repository, in
`~/.config/onerarrt-dev/` (override with `ONERARRT_DEV_DIR`):

- `legacy/`: any of `sonarr.db`, `radarr.db`, `prowlarr.db`, `jellyfin.db`,
  `library.db` and Jellyfin's `plugins/configurations/Jellyfin.Plugin.Tmdb.xml`.
- `env`: `ONERARRT_*` variables, such as `ONERARRT_OPENSUBTITLES_API_KEY`.

Then, in any worktree:

```bash
scripts/dev-seed.sh
```

```bash
set -a; . ~/.config/onerarrt-dev/env; set +a; cargo run -- serve
```

The seed imports every file present into the worktree's `onerarrt.db` (see
`docs/interop.md`, section 3.3) and prints counts, never the imported values.
Each worktree gets its own database because a migration on one branch can break
another branch's schema. Set `ONERARRT_BIN` to seed with an already built binary.

### Worktrees sharing a target directory

Worktrees of this repository that share one `CARGO_TARGET_DIR` (for example the
main checkout's `target/hot`) share cargo's fingerprints too: cargo may keep a
binary built from another branch and report it up to date. Give each worktree
its own target directory, or `touch` the files you changed before building.

## Tests

```bash
cargo test
```

151+ tests cover scan/rebuild, naming golden cases, import safety, indexers, quality scoring, downloads, playback, Jellyfin, metadata, matching, requests, backup and metrics.

### Browser end-to-end tests

Real Chrome drives the real binary: navigation, Library filters and search, movie and series pages, Play and close, pause/seek/speed, a 480p HLS transcode, Remote access and indexer forms, the reload banner, and the HTTP API (Range, HLS segments, restart).

```bash
cargo build --release   # or debug: the newest binary in target/ is used
./scripts/playwright-smoke.sh
```

Needs Node, Google Chrome and ffmpeg (not in `./check.sh`). Each run starts its own server on a free port with throwaway data; set `ONERARRT_BIN` to pick a binary. The UI is a canvas, so tests click by coordinates and compare pixels, the `<video>` element and the API calls the UI makes. About 45 s with 4 workers.


## Feature flags

Build only what you need. Default features enable everything.

```bash
# Media library and playback only
cargo build --release --no-default-features --features media

# *arr release pipeline (implies media)
cargo build --release --no-default-features --features arr

# Media-platform adapter (Jellyfin/Emby, implies media)
cargo build --release --no-default-features --features platform

# Media plus remote GPU dispatch through rrffmpeg (implies media)
cargo build --release --no-default-features --features rrffmpeg
```

The `rrffmpeg` build stays local until you set `ONERARRT_FFMPEG=rrffmpeg`.
Without that variable every call still runs the local `ffmpeg`.

At runtime, limit a full build with `ONERARRT_FEATURES` or `--features`:

```bash
ONERARRT_FEATURES=media ./target/release/onerarrt serve
./target/release/onerarrt serve --features media
```
