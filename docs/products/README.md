# Product Feature Parity Notes

Extensive feature inventories of the products onerarrt copies, one file per product. Use these as the parity checklist when implementing or reviewing features.

- [Jellyfin / Emby](jellyfin-emby.md)
- [Prowlarr](prowlarr.md)
- [Sonarr](sonarr.md)
- [Radarr](radarr.md)
- [Bazarr](bazarr.md)
- [Seerr (Overseerr/Jellyseerr)](seerr.md)
- [Autobrr](autobrr.md)
- [Qui (qBittorrent web UI)](qui.md)
- [Configarr (Recyclarr/TRaSH Guides)](configarr.md)

## Coverage map

| Product | onerarrt module(s) |
|---|---|
| Jellyfin/Emby | src/jellyfin, src/streaming, src/media, src/auth |
| Prowlarr | src/indexers, src/api |
| Sonarr | src/media, src/quality, src/import, src/naming, src/rss |
| Radarr | src/media, src/quality, src/import, src/naming |
| Bazarr | src/media (subtitles), src/streaming (burn-in) |
| Seerr | src/api (requests), src/db |
| Autobrr | src/rss, src/indexers, src/download |
| Qui | src/download |
| Configarr | src/quality, src/naming |

## Related

- [Interoperability and replacement design](../interop.md)

## Rule

When adding a feature, check the relevant product file first. If a feature exists upstream and is missing here, add it to the file and to the implementation plan.