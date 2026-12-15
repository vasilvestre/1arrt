# Jellyfin compatibility

Last updated: 2026-12-05.

## Server version

The adapter reports `12.4.0` as `Version` on `/System/Info` and `/System/Info/Public`. Jellyfin Web and the mobile apps refuse servers below their own minimum version, and an older value shows the "This server needs to be updated" alert. Set `ONERARRT_JELLYFIN_VERSION` to advertise another version without a rebuild.

## Protocol features

| Feature | Status | Evidence |
|---|---|---|
| System info and ping | Done | `tests/jellyfin/compat.rs`; reports a current `Version` |
| OpenAPI response contract | Done | `tests/jellyfin/contract.rs`; validates responses against the Jellyfin 12.4.0 OpenAPI schemas |
| Cross-origin requests (CORS) | Done | `tests/jellyfin/compat.rs`; preflights reflect the caller origin, as Jellyfin clients load the web UI from their own origin |
| Case-insensitive paths and Quick Connect probe | Done | `tests/jellyfin/compat.rs`; Jellyfin Media Player calls `/users/public`, `/Users/authenticatebyname` and `/QuickConnect/Enabled` |
| Login by name and current user | Done | `tests/jellyfin_compat.rs` |
| Item list, latest, counts and detail | Done | `tests/jellyfin_compat.rs` |
| Similar items, persons and genres | Done | `tests/jellyfin_compat.rs` |
| Playback: `master.m3u8`, direct stream, media sources | Done | `tests/playback_hls.rs` |
| Sessions, playback reporting, WebSocket | Done | `tests/jellyfin_compat.rs` |
| Images, chapters and trickplay | Done | `tests/jellyfin_compat.rs`; `/Items/.../Images/Primary` and `Backdrop` fetch the stored TMDB URLs and fall back to a transparent PNG when an item has no image |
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
- The OpenAPI contract fixture in `tests/jellyfin/jellyfin-openapi.json` comes from `https://api.jellyfin.org/openapi/jellyfin-openapi-stable.json`. Run `./scripts/jellyfin-openapi.sh` after adding or changing Jellyfin routes; it keeps only the spec paths matching `src/jellyfin/mod.rs` and the schemas they reference.
- Some older paths in `src/jellyfin/mod.rs`, such as `/Users/{id}/Items`, `/Users/{user}/Items/{item}` and `/Users/{id}/Items/Resume`, are not in the 12.4.0 spec (it uses `/UserItems/...`). Those legacy paths stay for older clients and are not covered by the OpenAPI fixture.
- `item_json` only advertises `ImageTags.Primary` and `BackdropImageTags` when the item metadata has `poster_url` or `backdrop_url`. Unmatched items have no stored artwork and return the transparent fallback image.
