#!/usr/bin/env bash
# Publish the public demo behind https://onearrt.vasilvestre.dev/demo/.
#
#   scripts/deploy-demo.sh --setup   first time: account, unit, config, media
#   scripts/deploy-demo.sh           build, upload, restart, sync media
#
# Same deployment as the dev instance with another name: onerarrt-demo on
# 127.0.0.1:8103, url_base "/demo", media in /srv/onerarrt-demo, no basic auth
# because the showcase site proxies it in public. Caddy refuses writes to the
# demo API, so a visitor can browse and play but not change the instance.
set -euo pipefail
cd "$(dirname "$0")/.."

host=${ONERARRT_DEV_HOST:-admin@83.149.65.110}
manifest=$(base64 -w0 scripts/demo-media.tsv)

ONERARRT_INSTANCE=onerarrt-demo \
ONERARRT_DEV_PORT=8103 \
ONERARRT_DEV_URL_BASE=/demo \
ONERARRT_DEV_MEDIA=/srv/onerarrt-demo \
ONERARRT_BASIC_AUTH=0 \
    scripts/deploy-dev.sh "$@"

# The manifest is the whole demo library. The server downloads each file once.
ssh "$host" "sudo bash -s -- $manifest" <<'REMOTE'
set -euo pipefail
media=/srv/onerarrt-demo/media
while IFS=$'\t' read -r rel url; do
    [[ -z $rel || ${rel:0:1} == '#' ]] && continue
    target="$media/$rel"
    [[ -f $target ]] && continue
    echo "Downloading $rel"
    install -d -m 0755 "$(dirname "$target")"
    curl -fsSL --retry 3 --output "$target.part" "$url"
    mv "$target.part" "$target"
done < <(printf '%s' "$1" | base64 -d)
chown -R onerarrt-demo:onerarrt-demo "$media/movies" "$media/tv"
REMOTE
ssh "$host" "curl -fsS -o /dev/null -X POST http://127.0.0.1:8103/demo/api/v1/scan"
echo "Demo: https://onearrt.vasilvestre.dev/demo/"
