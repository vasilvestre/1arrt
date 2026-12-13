#!/usr/bin/env bash
# Run a demo anyone can open: a throwaway library with one public-domain film, real posters
# when a TMDB key is set.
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
# Nosferatu (1922) is CC0 on archive.org and 640x480, so the demo can serve it anywhere and it
# still looks like a film behind the glass.
film_url=${DEMO_FILM_URL:-https://archive.org/download/Nosferatu1922/Nosferatu.mp4}
film="$dir/media/movies/Nosferatu (1922)/Nosferatu (1922).mp4"

# Always build: cargo is incremental, and a stale binary would miss the read-only key guard.
cargo build --release --features media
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

if [[ ! -f $film ]]; then
    echo "Downloading the film once, about 570 MB: $film_url"
    mkdir -p "$(dirname "$film")"
    # `--continue-at -` reads the size of an existing partial file, so it needs one.
    resume=()
    [[ -f "$film.part" ]] && resume=(--continue-at -)
    curl --fail --location --progress-bar "${resume[@]}" --output "$film.part" "$film_url"
    mv "$film.part" "$film"
fi

# Scan on every start: it is incremental, so a warm demo spends a second here.
"$bin" scan --config "$dir/config.toml" --json >/dev/null

if [[ -n ${ONERARRT_TMDB_API_KEY:-} ]]; then
    echo "TMDB: key from the environment, read-only in the settings page"
else
    echo "TMDB: no key, so no posters. Set ONERARRT_TMDB_API_KEY to add them."
fi
echo "Demo on http://${bind}/, database and media under $root"
exec "$bin" serve --config "$dir/config.toml" --features media
