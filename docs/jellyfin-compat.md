# Jellyfin compatibility

Last updated: 2026-12-05.

## Server version

The adapter reports `12.4.0` as `Version` on `/System/Info` and `/System/Info/Public`. Jellyfin Web and the mobile apps refuse servers below their own minimum version, and an older value shows the "This server needs to be updated" alert. Set `ONERARRT_JELLYFIN_VERSION` to advertise another version without a rebuild.

## Protocol features

| Feature | Status | Evidence |
|---|---|---|
| System info and ping | Done | `tests/jellyfin_compat.rs`; reports a current `Version` |
| Login by name and current user | Done | `tests/jellyfin_compat.rs` |
| Item list, latest, counts and detail | Done | `tests/jellyfin_compat.rs` |
| Similar items, persons and genres | Done | `tests/jellyfin_compat.rs` |
| Playback: `master.m3u8`, direct stream, media sources | Done | `tests/playback_hls.rs` |
| Sessions, playback reporting, WebSocket | Done | `tests/jellyfin_compat.rs` |
| Images, chapters and trickplay | Done | `tests/jellyfin_compat.rs` |
| Playlists, collections, next up and upcoming | Done | `tests/jellyfin_compat.rs` |
| Downloads | Done | `tests/library_api.rs` |
| Live TV, plugins and full transcode profiles | Missing | not implemented |

## Client matrix

| Client | Version | Status |
|---|---|---|
| Jellyfin Web | - | Blocked: no real client on this host |
| Findroid | - | Blocked: no real client on this host |
| Infuse | - | Blocked: no real client on this host |
| Emby mobile | - | Blocked: no real client on this host |

The adapter tests exercise the HTTP contract. No real client has been run against onerarrt, so the matrix stays blocked. Run a client against a staging server, then fill the version and verified features.

## Notes

- Ticks use 100ns units.
- Item ids are UUID v5 values derived from the item path.
