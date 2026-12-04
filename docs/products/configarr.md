# Configarr (Recyclarr / TRaSH Guides) — Feature Parity Notes

Products: Configarr (raydak-labs) and Recyclarr, plus TRaSH Guides (guide-sync). Role: sync TRaSH Guides custom formats, quality profiles, quality definitions (file sizes), naming schemes, media management to Sonarr/Radarr. onerarrt can integrate these as built-in quality profile templates and naming templates.

## 1. What it syncs

- Custom Formats (CFs): individual or curated groups, with scores.
- Custom Format Groups.
- Quality Profiles: create from scratch or sync guide-backed definitions; upgrade settings, qualities, score sets.
- Quality Definitions (file sizes): guide-recommended quality sizes with per-quality overrides; per-profile sizes on Sonarr v5.
- Media Naming: file and folder naming formats from guides, exclude specific formats.
- Media Management: how Sonarr/Radarr handle Propers and Repacks.

## 2. Custom content

- Define your own custom formats and quality profiles beyond guides.
- Merge order: TRaSH-Guides -> LocalFiles -> CFs in Config (Configarr).
- Custom formats for different languages/countries (e.g., Germany).
- All CustomFormat specifications supported.

## 3. Providers / sources

- Sync from TRaSH-Guides.
- Sync with local file CFs.
- Provide CFs directly in config (JSON/YAML).
- Compatible with recyclarr templates (Configarr).
- Predefined config files/templates (Recyclarr).

## 4. Operation

- Runs as scheduled job (cron) in Docker/Kubernetes.
- Multi-instance support (any number of Sonarr/Radarr instances, filtered by name/type).
- Preview/dry-run mode.
- Secrets & variables (!secret, !env_var).
- Templates and reusable YAML includes.
- HTTP API (Recyclarr): start syncs, query results.
- Notifications (Apprise): Discord, Slack, email, etc. with configurable verbosity.
- Monitoring: health probes, Prometheus metrics, JSON logs, OpenTelemetry.
- Backups of target instance config before sync (Recyclarr).

## 5. Guide-sync feature matrix (Notifiarr/Recyclarr/Configarr/Clonarr)

Synced items (all four): Custom Formats, CF Groups, Quality Profiles, Quality Definitions (file sizes), Naming Scheme.
Setup/operation differences:
- GUI: Notifiarr and Clonarr have GUI; Recyclarr and Configarr CLI/config-driven.
- Predefined templates: Recyclarr and Configarr.
- Multi-instance: all.
- Notifications: Notifiarr, Recyclarr, Clonarr (Configarr lacks).
- Whisparr/Readarr/Lidarr: Configarr only.
- Naming: all.

## 6. onerarrt mapping

- onerarrt should ship built-in quality profiles and custom formats derived from TRaSH Guides (as templates), plus naming templates. Configarr-style sync is a scheduled task that updates profiles from a remote/local guide source. Implement as: quality profile templates in src/quality, scheduled task, optional fetch of guide JSON, merge with user overrides. No external process.