#!/usr/bin/env bash
# Deploy this checkout to the dev server (janus) as a static musl binary.
#
#   scripts/deploy-dev.sh --setup   first time: account, unit, ffmpeg, test media, basic auth
#   scripts/deploy-dev.sh           build, upload, restart; rolls back if /readyz fails
#
# The server runs as the `onerarrt-dev` system account (no login, no sudo) on
# 127.0.0.1:$ONERARRT_DEV_PORT; the proxy in front of it is configured separately.
# The basic-auth password is generated on the server and kept root-only in
# /etc/onerarrt-dev/basic-auth; this script never prints it.
set -euo pipefail
cd "$(dirname "$0")/.."

host=${ONERARRT_DEV_HOST:-admin@83.149.65.110}
port=${ONERARRT_DEV_PORT:-8101}
url_base=${ONERARRT_DEV_URL_BASE:-}
setup=false
[[ ${1:-} == --setup ]] && setup=true

target=x86_64-unknown-linux-musl
# Its own target dir: a shared one gets overwritten by builds in other worktrees.
export CARGO_TARGET_DIR=${ONERARRT_DEV_TARGET_DIR:-target/dev-musl}
cargo build --release --target "$target"
bin="$CARGO_TARGET_DIR/$target/release/onerarrt"
rev=$(git rev-parse --short HEAD)$(git diff --quiet HEAD || echo -dirty)

scp -q "$bin" "$host:/tmp/onerarrt-dev.new"
# ssh joins its arguments into one string: quote them so an empty url_base survives.
ssh "$host" "sudo bash -s -- $(printf '%q ' "$setup" "$port" "$url_base" "$rev")" <<'REMOTE'
set -euo pipefail
setup=$1 port=$2 url_base=$3 rev=$4
lib=/usr/local/lib/onerarrt-dev etc=/etc/onerarrt-dev data=/var/lib/onerarrt-dev

if [[ $setup == true ]]; then
    id onerarrt-dev >/dev/null 2>&1 ||
        useradd --system --home-dir "$data" --create-home --shell /usr/sbin/nologin onerarrt-dev
    command -v ffmpeg >/dev/null || DEBIAN_FRONTEND=noninteractive apt-get install -y -q ffmpeg >/dev/null
    install -d -o root -g root -m 0755 "$lib"
    install -d -o root -g onerarrt-dev -m 0750 "$etc"
    install -d -o onerarrt-dev -g onerarrt-dev -m 0750 "$data" "$data/media/movies" "$data/media/tv/Test Show/Season 01"
    cat > "$etc/config.toml" <<EOF
bind = "127.0.0.1:$port"
url_base = "$url_base"

[database]
path = "$data/onerarrt.db"

[roots]
movies = "$data/media/movies"
tv = "$data/media/tv"

[access]
listen = ["127.0.0.1:$port"]
EOF
    chmod 0640 "$etc/config.toml"; chown root:onerarrt-dev "$etc/config.toml"
    # A tiny library to browse and play: real files would need the seedbox mounted.
    gen() { [[ -f $2 ]] || runuser -u onerarrt-dev -- ffmpeg -nostdin -loglevel error -f lavfi -i "testsrc2=size=1280x720:rate=24:duration=$1" \
        -f lavfi -i "sine=frequency=440:duration=$1" -c:v libx264 -preset veryfast -c:a aac -shortest "$2"; }
    gen 120 "$data/media/movies/Test Movie (2024).mkv"
    gen 60 "$data/media/tv/Test Show/Season 01/Test Show - S01E01.mkv"
    gen 60 "$data/media/tv/Test Show/Season 01/Test Show - S01E02.mkv"
    cat > /etc/systemd/system/onerarrt-dev.service <<EOF
[Unit]
Description=onerarrt dev server
After=network-online.target

[Service]
User=onerarrt-dev
Group=onerarrt-dev
WorkingDirectory=$data
ExecStart=$lib/onerarrt serve --config $etc/config.toml
Restart=on-failure
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ReadWritePaths=$data
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictSUIDSGID=yes
LockPersonality=yes
CapabilityBoundingSet=
SystemCallArchitectures=native

[Install]
WantedBy=multi-user.target
EOF
    systemctl daemon-reload
    systemctl enable -q onerarrt-dev.service
fi

[[ -f $lib/onerarrt ]] && cp -p "$lib/onerarrt" "$lib/onerarrt.prev"
install -o root -g root -m 0755 /tmp/onerarrt-dev.new "$lib/onerarrt"
rm -f /tmp/onerarrt-dev.new
systemctl restart onerarrt-dev.service

ready() { for _ in $(seq 30); do curl -fsS -o /dev/null "http://127.0.0.1:$port$url_base/readyz" && return 0; sleep 1; done; return 1; }
if ! ready; then
    echo "readyz failed: rolling back" >&2
    journalctl -u onerarrt-dev -n 20 --no-pager >&2 || true
    if [[ -f $lib/onerarrt.prev ]]; then
        # Rename over the running binary: writing into it fails with "text file busy".
        cp -p "$lib/onerarrt.prev" "$lib/onerarrt.rollback"
        mv -f "$lib/onerarrt.rollback" "$lib/onerarrt"
        systemctl restart onerarrt-dev.service
    fi
    exit 1
fi

if [[ $setup == true && ! -f $etc/basic-auth ]]; then
    password=$(head -c 18 /dev/urandom | base64 | tr -d '/+=')
    umask 077; printf 'dev:%s\n' "$password" > "$etc/basic-auth"
    curl -fsS -o /dev/null -X POST -H 'Content-Type: application/json' \
        -d "{\"listen\":[\"127.0.0.1:$port\"],\"basic_user\":\"dev\",\"basic_password\":\"$password\"}" \
        "http://127.0.0.1:$port$url_base/api/v1/settings/access"
    # Saving access settings reopens the listener: wait for it before the first scan.
    ready && curl -fsS -o /dev/null -X POST "http://127.0.0.1:$port$url_base/api/v1/scan"
fi
echo "onerarrt-dev $rev is up on 127.0.0.1:$port$url_base/"
REMOTE
