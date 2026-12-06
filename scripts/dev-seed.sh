#!/usr/bin/env bash
# Seed this worktree's onerarrt.db from data kept outside the repository, so every
# worktree starts from the same real setup without copying secrets into git.
#
#   ~/.config/onerarrt-dev/legacy/   sonarr.db radarr.db prowlarr.db jellyfin.db
#                                    Jellyfin.Plugin.Tmdb.xml (any present are imported)
#   ~/.config/onerarrt-dev/env       ONERARRT_* variables; load it before running:
#                                    set -a; . ~/.config/onerarrt-dev/env; set +a
#
# Prints import counts only, never the imported values.
set -euo pipefail
cd "$(dirname "$0")/.."

dir="${ONERARRT_DEV_DIR:-$HOME/.config/onerarrt-dev}/legacy"
if [[ ! -d "$dir" ]]; then
  echo "no $dir: create it and drop the legacy databases there" >&2
  exit 1
fi
if [[ -n "${ONERARRT_BIN:-}" ]]; then
  run=("$ONERARRT_BIN")
else
  run=(cargo run -q --)
fi

# Catalog first, so Jellyfin watched state finds the imported paths.
for entry in sonarr:sonarr.db radarr:radarr.db prowlarr:prowlarr.db \
  jellyfin:jellyfin.db jellyfin:library.db jellyfin:Jellyfin.Plugin.Tmdb.xml; do
  source="${entry%%:*}" file="$dir/${entry#*:}"
  [[ -f "$file" ]] || continue
  "${run[@]}" import-legacy --source "$source" --file "$file" --json
done
