#!/usr/bin/env bash
# Browser end-to-end tests: real Chrome driving the real binary.
# Each run starts its own onerarrt (free port, throwaway database, ffmpeg media).
# Needs: node, google-chrome, ffmpeg, and a built binary (target/release or target/debug;
# the newest wins, or set ONERARRT_BIN). Set ONERARRT_BASE_URL to test a running server instead.
set -euo pipefail
cd "$(dirname "$0")/../e2e/playwright"
for tool in node ffmpeg; do
    command -v "$tool" >/dev/null || { echo "$tool is required" >&2; exit 2; }
done
[ -d node_modules ] || npm install
exec npx playwright test "$@"
