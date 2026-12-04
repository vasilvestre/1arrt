# UI + Integration Plan

## Design direction (match *arr)
- Dark theme only, neutral grays, a single accent color (indigo).
- Left sidebar 240px: app brand, grouped nav (Library, Discover, Activity, System).
- Content area: max-width 1200, padding 32, page header with title + subtitle + primary action.
- Cards: layer_02 surface, 12px radius, 1px border, 16px padding.
- Typography: title 20/28 semibold, body 14/20, caption 12/16 muted.
- Empty states with icon, message, action.
- Forms: visible labels, 44px inputs, helper text, inline validation.
- Consistent 8px spacing scale.

## Workstreams (parallel, isolated files)
1. **ui-foundation**: theme.rs, lib.rs shell, ui/src/components.rs (PageHeader, Section, EmptyState, Stat, ListRow).
2. **ui-settings**: ui/src/screens/settings.rs — indexer types (Torznab, Newznab, Prowlarr), API key, test, list.
3. **ui-home-library**: ui/src/screens/home.rs, library.rs, detail.rs, seasons.rs.
4. **ui-activity**: ui/src/screens/search.rs, downloads.rs, calendar.rs, tasks.rs, requests.rs, player.rs, login.rs.
5. **backend-indexers**: indexers/mod.rs + api/mod.rs — Torznab/Newznab/Prowlarr clients with API key, test endpoint, search merge, persistence in SQLite.
6. **backend-downloads**: download/mod.rs + db — qBittorrent login/add/list/remove, blacklist, queue states.
7. **backend-tests**: tests for indexers (wiremock), downloads (wiremock), API.

## Integration rules
- Only the owner of a file edits it. Foundation lands first; pages depend on `components.rs` API.
- No page edits lib.rs; nav lives in lib.rs owned by foundation.
- Backend task owns api/mod.rs and indexers/mod.rs; no page touches them.
