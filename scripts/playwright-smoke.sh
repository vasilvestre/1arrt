#!/usr/bin/env bash
# Run the Playwright UI smoke tests against a running onerarrt server.
set -euo pipefail
cd "$(dirname "$0")/.."
if ! command -v npx >/dev/null; then
    echo "npx is required: install Node.js first" >&2
    exit 2
fi
cd tests/playwright
if [ ! -d node_modules ]; then
    npm install
    npx playwright install chromium
fi
ONERARRT_BASE_URL="${ONERARRT_BASE_URL:-http://127.0.0.1:8096}" npx playwright test
