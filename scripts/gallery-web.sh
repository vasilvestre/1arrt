#!/usr/bin/env bash
# Build the component gallery for the web, with the demo film beside it so the watch story
# plays: publish the whole output folder.
#
#   scripts/gallery-web.sh                 # target/gallery-web
#   scripts/gallery-web.sh /srv/gallery    # somewhere else
#
# `scripts/demo.sh` downloads the film once. Without it the gallery still builds, and the watch
# story shows its still frame.
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-target/gallery-web}
scripts/web-build.sh onerarrt-ui --example gallery --out "$out" \
    --title "onerarrt · component gallery"

film=$(find "${DEMO_DIR:-.demo}/media/movies" -name '*.mp4' -print -quit 2>/dev/null || true)
if [[ -n ${film:-} ]]; then
    mkdir -p "$out/media"
    cp "$film" "$out/media/demo-film.mp4"
    echo "Watch story film: $out/media/demo-film.mp4"
else
    echo "No film cached (run scripts/demo.sh once): the watch story shows its still frame."
fi
