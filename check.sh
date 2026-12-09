#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

# Keep check artifacts in their own cache. The main target/ stays warm for
# `forge run` and release builds, and repeated checks reuse target/hot. The
# first run after this change is a full rebuild.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target/hot}"

forge fmt --check
forge clippy --all-targets --all-features -- -D warnings
# Optional modules must stay buildable on their own (see AGENTS.md).
forge clippy --all-targets --no-default-features -- -D warnings
forge clippy --all-targets --no-default-features --features media -- -D warnings

# nextest runs each test in its own process, which catches leaked state and
# gives one line per test. It does not run doctests, so those stay on forge
# test. Fall back to forge test when nextest is not installed.
if forge nextest --version >/dev/null 2>&1; then
    echo "tests: forge nextest (target: $CARGO_TARGET_DIR)"
    # Transcode tests share a fixed ffmpeg work directory, so run serially.
    forge nextest run --test-threads=1
    forge test --doc
else
    echo "tests: forge test (install cargo-nextest for faster runs)"
    forge test
fi

forge build

# The trimmed builds are release gates: `media` is the product that ships
# without the *arr pipeline, so it must compile. Each config keeps its own
# target dir so the check stays warm between runs.
for feat in "" "media" "media,platform"; do
    name="${feat:-none}"
    echo "check: --no-default-features --features '$feat'"
    CARGO_TARGET_DIR="target/features/${name/,/+}" \
        forge check --quiet --no-default-features --features "$feat"
done
# rune pin check: every rune git dependency uses the same rev
revs=$(grep -o 'anomalyco/rune", rev = "[0-9a-f]*"' Cargo.toml | sort -u | wc -l)
if [ "$revs" -ne 1 ]; then echo "rune git dependencies must share one rev"; exit 1; fi
echo "check.sh OK"
