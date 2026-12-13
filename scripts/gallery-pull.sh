#!/usr/bin/env bash
# Put the newest component gallery on the showcase site. Runs on janus from a timer, so CI
# never holds an SSH key: every push to main publishes the gallery in the rolling `dev`
# release, and this script copies it into /srv/onearrt-site/gallery-app.
#
#   scripts/gallery-pull.sh --install   install the unit and the 5 minute timer, enable them
#   scripts/gallery-pull.sh             pull once (the timer runs this)
#
# The film stays where it is: it is excluded from the sync and never uploaded. Override
# ONERARRT_SITE_DIR, ONERARRT_SITE_OWNER, ONERARRT_REPO or ONERARRT_PULL_INTERVAL as needed.
set -euo pipefail

repo=${ONERARRT_REPO:-vasilvestre/OneArrt}
dir=${ONERARRT_SITE_DIR:-/srv/onearrt-site}
owner=${ONERARRT_SITE_OWNER:-dots}
interval=${ONERARRT_PULL_INTERVAL:-5min}

if [[ ${1:-} == --install ]]; then
    install -m 0755 "$(readlink -f "$0")" /usr/local/bin/onerarrt-gallery-pull
    cat > /etc/systemd/system/onerarrt-gallery-pull.service <<'EOF'
[Unit]
Description=Pull the newest component gallery from the GitHub release
After=network-online.target
Wants=network-online.target

[Service]
Type=oneshot
ExecStart=/usr/local/bin/onerarrt-gallery-pull
EOF
    cat > /etc/systemd/system/onerarrt-gallery-pull.timer <<EOF
[Unit]
Description=Check for a newer component gallery every $interval

[Timer]
OnBootSec=2min
OnUnitActiveSec=$interval
Unit=onerarrt-gallery-pull.service

[Install]
WantedBy=timers.target
EOF
    systemctl daemon-reload
    systemctl enable --now onerarrt-gallery-pull.timer
    echo "Installed onerarrt-gallery-pull.timer ($interval)"
    exit 0
fi

api="https://api.github.com/repos/$repo/releases/tags/dev"
asset="https://github.com/$repo/releases/download/dev/gallery-app.tar.gz"
marker="$dir/.gallery-commit"

# The dev release is deleted and recreated on every push, so an empty answer here means
# "the release is being rebuilt, try again next tick". Exit 0 so the timer stays green.
sha=$(curl -fsS "$api" 2>/dev/null |
    python3 -c 'import json,sys; print(json.load(sys.stdin)["target_commitish"])' 2>/dev/null) || true
if [[ -z ${sha:-} ]]; then
    echo "no dev release right now"
    exit 0
fi
if [[ -f $marker && $(<"$marker") == "$sha" ]]; then
    exit 0
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# A release built before the gallery step has no asset: also a "next tick" case.
if ! curl -fsSL "$asset" -o "$tmp/gallery.tar.gz"; then
    echo "dev release $sha has no gallery asset yet"
    exit 0
fi
mkdir "$tmp/app"
tar -xzf "$tmp/gallery.tar.gz" -C "$tmp/app"
# A truncated asset must not reach the site: the page needs both files to boot.
[[ -f $tmp/app/index.html && -f $tmp/app/app_bg.wasm ]] || { echo "gallery asset is incomplete" >&2; exit 1; }

rsync -a --delete --exclude 'media/' "$tmp/app/" "$dir/gallery-app/"
chown -R "$owner:$owner" "$dir/gallery-app"
echo "$sha" > "$marker"
chown "$owner:$owner" "$marker"
echo "Gallery updated to ${sha:0:7}"
