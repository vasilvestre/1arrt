#!/usr/bin/env bash
# Browser end-to-end tests: real Chrome driving the real binary.
# Each run starts its own onerarrt (free port, throwaway database, ffmpeg media).
# Needs: node, google-chrome, ffmpeg. The script builds the binary it tests
# (target/debug, features `syncplay` so the SyncPlay spec can run); set
# ONERARRT_BIN to test another build, or ONERARRT_BASE_URL to test a running server.
set -euo pipefail
cd "$(dirname "$0")/../e2e/playwright"
for tool in node ffmpeg; do
    command -v "$tool" >/dev/null || { echo "$tool is required" >&2; exit 2; }
done
[ -d node_modules ] || npm install
if [ -z "${ONERARRT_BIN:-}" ]; then
    (cd ../.. && cargo build --features syncplay)
    export ONERARRT_BIN="$(cd ../.. && pwd)/target/debug/onerarrt"
fi
exec npx playwright test "$@"
