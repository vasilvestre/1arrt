#!/usr/bin/env bash
# Publish the showcase site to janus.
#
#   scripts/deploy-site.sh          build site/ then rsync the static export
#
# The site is a static export: Next.js output plus the Rune gallery build in
# site/public/gallery-app (make it with scripts/gallery-web.sh site/public/gallery-app).
# Caddy serves /srv/onearrt-site and proxies /demo to the onerarrt-demo instance.
set -euo pipefail
cd "$(dirname "$0")/.."

host=${ONERARRT_SITE_HOST:-admin@83.149.65.110}
dir=${ONERARRT_SITE_DIR:-/srv/onearrt-site}

[[ -f site/public/gallery-app/index.html ]] ||
    { echo "gallery missing: run scripts/gallery-web.sh site/public/gallery-app" >&2; exit 2; }

(cd site && npm run build)

# The film is 550 MB and never changes: upload it once, keep it off the incremental sync.
rsync -a --delete --rsync-path="sudo rsync" --exclude 'gallery-app/media/' \
    site/out/ "$host:$dir/"
rsync -a --rsync-path="sudo rsync" --ignore-existing \
    site/out/gallery-app/media/ "$host:$dir/gallery-app/media/"

echo "Published to https://onearrt.vasilvestre.dev"
