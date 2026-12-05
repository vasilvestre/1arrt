#!/usr/bin/env bash
# Package one release binary with the files a new install needs.
set -euo pipefail

usage="usage: package-release.sh VERSION TARGET BINARY OUT_DIR [SUFFIX]"
version=${1:?$usage}
target=${2:?$usage}
binary=${3:?$usage}
out=${4:?$usage}
suffix=${5:-}

[[ -f $binary ]] || { echo "missing binary: $binary" >&2; exit 1; }
mkdir -p "$out"
out=$(cd "$out" && pwd)

name="onerarrt${suffix}-${version}-${target}"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

mkdir -p "$stage/$name"
cp "$binary" "$stage/$name/"
cp config.example.toml README.md "$stage/$name/"

if [[ $target == *windows* ]]; then
    archive="$out/$name.zip"
    rm -f "$archive"
    if command -v 7z >/dev/null 2>&1; then
        (cd "$stage" && 7z a -tzip "$archive" "$name" >/dev/null)
    elif command -v zip >/dev/null 2>&1; then
        (cd "$stage" && zip -qr "$archive" "$name")
    else
        echo "need 7z or zip to package a Windows release" >&2
        exit 1
    fi
else
    archive="$out/$name.tar.gz"
    tar -czf "$archive" -C "$stage" "$name"
fi

echo "$archive"
