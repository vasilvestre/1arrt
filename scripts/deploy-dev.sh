#!/usr/bin/env bash
# Deploy this checkout to the dev server (janus) as a static musl binary.
#
#   scripts/deploy-dev.sh --setup   first time: account, unit, ffmpeg, test media, basic auth
#   scripts/deploy-dev.sh           build, upload, restart; rolls back if /readyz fails
#
# The server runs as the `onerarrt-dev` system account (no login, no sudo) on
# 127.0.0.1:$ONERARRT_DEV_PORT; the proxy in front of it is configured separately.
# Media lives on janus in /srv/onerarrt-dev, filled by qBittorrent (onerarrt-qbit),
# whose traffic alone goes through the PMSS VPN; that part is set up by hand, see
# ~/homelab/servers/janus/README.md. Transcodes run on the local CPU.
# The basic-auth password is generated on the server and kept root-only in
# /etc/onerarrt-dev/basic-auth; this script never prints it.
set -euo pipefail
cd "$(dirname "$0")/.."

host=${ONERARRT_DEV_HOST:-admin@83.149.65.110}
port=${ONERARRT_DEV_PORT:-8101}
url_base=${ONERARRT_DEV_URL_BASE:-}
# The instance name names the account, the unit, the config and the data folder, so a
# second deployment (the public demo) is this script with different names.
name=${ONERARRT_INSTANCE:-onerarrt-dev}
media_root=${ONERARRT_DEV_MEDIA:-/srv/$name}
# 0 leaves the app open, for a public instance behind its own proxy rules.
basic_auth=${ONERARRT_BASIC_AUTH:-1}
setup=false
[[ ${1:-} == --setup ]] && setup=true

target=x86_64-unknown-linux-musl
# Its own target dir: a shared one gets overwritten by builds in other worktrees.
export CARGO_TARGET_DIR=${ONERARRT_DEV_TARGET_DIR:-target/dev-musl}
cargo build --release --target "$target"
bin="$CARGO_TARGET_DIR/$target/release/onerarrt"
rev=$(git rev-parse --short HEAD)$(git diff --quiet HEAD || echo -dirty)

scp -q "$bin" "$host:/tmp/$name.new"
# ssh joins its arguments into one string: quote them so an empty url_base survives.
ssh "$host" "sudo bash -s -- $(printf '%q ' "$setup" "$port" "$url_base" "$rev" "$name" "$media_root" "$basic_auth")" <<'REMOTE'
set -euo pipefail
setup=$1 port=$2 url_base=$3 rev=$4 name=$5 media_root=$6 auth=$7
lib=/usr/local/lib/$name etc=/etc/$name data=/var/lib/$name

if [[ $setup == true ]]; then
    id $name >/dev/null 2>&1 ||
        useradd --system --home-dir "$data" --create-home --shell /usr/sbin/nologin $name
    command -v ffmpeg >/dev/null || DEBIAN_FRONTEND=noninteractive apt-get install -y -q ffmpeg >/dev/null
    install -d -o root -g root -m 0755 "$lib"
    install -d -o root -g $name -m 0750 "$etc"
    install -d -o $name -g $name -m 0750 "$data"
    install -d -o $name -g $name -m 0755 "$media_root/media/movies" "$media_root/media/tv"
    cat > "$etc/config.toml" <<EOF
bind = "127.0.0.1:$port"
url_base = "$url_base"

[database]
path = "$data/onerarrt.db"

[roots]
movies = "$media_root/media/movies"
tv = "$media_root/media/tv"

[access]
listen = ["127.0.0.1:$port"]
EOF
    chmod 0640 "$etc/config.toml"; chown root:$name "$etc/config.toml"
    # Secrets stay out of git and out of the mode-0640 config: one KEY=value per line.
    [[ -f "$etc/env" ]] || install -o root -g root -m 0600 /dev/null "$etc/env"
    cat > /etc/systemd/system/$name.service <<EOF
[Unit]
Description=onerarrt $name
After=network-online.target onerarrt-qbit.service

[Service]
User=$name
Group=$name
WorkingDirectory=$data
ExecStart=$lib/onerarrt serve --config $etc/config.toml
Environment=ONERARRT_TRANSCODE_DIR=$data/transcode
EnvironmentFile=-$etc/env
Restart=on-failure
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ReadWritePaths=$data $media_root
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
    systemctl enable -q $name.service
fi

[[ -f $lib/onerarrt ]] && cp -p "$lib/onerarrt" "$lib/onerarrt.prev"
install -o root -g root -m 0755 /tmp/$name.new "$lib/onerarrt"
rm -f /tmp/$name.new
systemctl restart $name.service

ready() { for _ in $(seq 30); do curl -fsS -o /dev/null "http://127.0.0.1:$port$url_base/readyz" && return 0; sleep 1; done; return 1; }
if ! ready; then
    echo "readyz failed: rolling back" >&2
    journalctl -u $name -n 20 --no-pager >&2 || true
    if [[ -f $lib/onerarrt.prev ]]; then
        # Rename over the running binary: writing into it fails with "text file busy".
        cp -p "$lib/onerarrt.prev" "$lib/onerarrt.rollback"
        mv -f "$lib/onerarrt.rollback" "$lib/onerarrt"
        systemctl restart $name.service
    fi
    exit 1
fi

if [[ $setup == true && ! -f $etc/basic-auth && $auth != 0 ]]; then
    password=$(head -c 18 /dev/urandom | base64 | tr -d '/+=')
    umask 077; printf 'dev:%s\n' "$password" > "$etc/basic-auth"
    curl -fsS -o /dev/null -X POST -H 'Content-Type: application/json' \
        -d "{\"listen\":[\"127.0.0.1:$port\"],\"basic_user\":\"dev\",\"basic_password\":\"$password\"}" \
        "http://127.0.0.1:$port$url_base/api/v1/settings/access"
    # Saving access settings reopens the listener: wait for it before the first scan.
    ready && curl -fsS -o /dev/null -X POST "http://127.0.0.1:$port$url_base/api/v1/scan"
fi
echo "$name $rev is up on 127.0.0.1:$port$url_base/"
REMOTE
