#!/usr/bin/env bash
# Run a demo anyone can open: a throwaway library with public-domain films and a TV
# series, real posters when a TMDB key is set.
#
#   ONERARRT_TMDB_API_KEY=... scripts/demo.sh
#   DEMO_BIND=0.0.0.0:8097 DEMO_DIR=/srv/demo scripts/demo.sh
#
# The key comes from the environment only. `scripts/demo.sh` hands it to a server whose
# settings page shows it as read-only, so nobody can replace the demo's key from the browser.
set -euo pipefail
cd "$(dirname "$0")/.."

dir=${DEMO_DIR:-.demo}
bind=${DEMO_BIND:-127.0.0.1:8097}
port=${bind##*:}
manifest=scripts/demo-media.tsv

# Always build: cargo is incremental, and a stale binary would miss the read-only key guard.
cargo build --release --features media,platform
bin=${ONERARRT_BIN:-target/release/onerarrt}

mkdir -p "$dir/data" "$dir/media/movies" "$dir/media/tv" "$dir/media/anime" \
    "$dir/media/music" "$dir/media/.trash"
root=$(pwd)/$dir
cat >"$dir/config.toml" <<TOML
bind = "$bind"

[database]
path = "$root/data/onerarrt.db"

[roots]
movies = "$root/media/movies"
tv = "$root/media/tv"
anime = "$root/media/anime"
music = "$root/media/music"
trash = "$root/media/.trash"
TOML

while IFS=$'\t' read -r rel url; do
    [[ -z $rel || ${rel:0:1} == '#' ]] && continue
    target="$dir/media/$rel"
    [[ -f $target ]] && continue
    echo "Downloading $rel"
    mkdir -p "$(dirname "$target")"
    # `--continue-at -` reads the size of an existing partial file, so it needs one.
    resume=()
    [[ -f "$target.part" ]] && resume=(--continue-at -)
    curl --fail --location --progress-bar "${resume[@]}" --output "$target.part" "$url"
    mv "$target.part" "$target"
done <"$manifest"

# Scan on every start: it is incremental, so a warm demo spends a second here.
"$bin" scan --config "$dir/config.toml" --json >/dev/null

if [[ -n ${ONERARRT_TMDB_API_KEY:-} ]]; then
    echo "TMDB: key from the environment, read-only in the settings page"
else
    echo "TMDB: no key, so no posters. Set ONERARRT_TMDB_API_KEY to add them."
fi
echo "Demo on http://${bind}/, database and media under $root"
exec "$bin" serve --config "$dir/config.toml" --features media,platform
