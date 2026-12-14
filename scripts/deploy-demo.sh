#!/usr/bin/env bash
# Publish the public demo behind https://onearrt.vasilvestre.dev/demo/.
#
#   scripts/deploy-demo.sh --setup   first time: account, unit, config, film
#   scripts/deploy-demo.sh           build, upload, restart
#
# Same deployment as the dev instance with another name: onerarrt-demo on
# 127.0.0.1:8103, url_base "/demo", media in /srv/onerarrt-demo, no basic auth
# because the showcase site proxies it in public. Caddy refuses writes to the
# demo API, so a visitor can browse and play but not change the instance.
set -euo pipefail
cd "$(dirname "$0")/.."

host=${ONERARRT_DEV_HOST:-admin@83.149.65.110}
film_url=${DEMO_FILM_URL:-https://archive.org/download/Nosferatu1922/Nosferatu.mp4}
media=/srv/onerarrt-demo/media/movies
film="$media/Nosferatu (1922)/Nosferatu (1922).mp4"

ONERARRT_INSTANCE=onerarrt-demo \
ONERARRT_DEV_PORT=8103 \
ONERARRT_DEV_URL_BASE=/demo \
ONERARRT_DEV_MEDIA=/srv/onerarrt-demo \
ONERARRT_BASIC_AUTH=0 \
    scripts/deploy-dev.sh "$@"

# One CC0 film is the whole demo library. The server downloads it once.
ssh "$host" "sudo test -f '$film' ||
    { sudo install -d -o onerarrt-demo -g onerarrt-demo -m 0755 '$media/Nosferatu (1922)' &&
      sudo curl -fsSL -o '$film' '$film_url'; }"
ssh "$host" "curl -fsS -o /dev/null -X POST http://127.0.0.1:8103/demo/api/v1/scan"
echo "Demo: https://onearrt.vasilvestre.dev/demo/"
