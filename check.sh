#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

forge fmt --check
forge clippy --all-targets --all-features -- -D warnings
# Optional modules must stay buildable on their own (see AGENTS.md).
forge clippy --all-targets --no-default-features -- -D warnings
forge clippy --all-targets --no-default-features --features media -- -D warnings

# nextest runs each test in its own process, which catches leaked state and
# gives one line per test. It does not run doctests, so those stay on forge
# test. Fall back to forge test when nextest is not installed.
if forge nextest --version >/dev/null 2>&1; then
    echo "tests: forge nextest"
    # Transcode tests share a fixed ffmpeg work directory, so run serially.
    forge nextest run --test-threads=1
    forge test --doc
else
    echo "tests: forge test (install cargo-nextest for faster runs)"
    forge test
fi

# tear model tests drive the real app under concurrency (see AGENTS.md).
if ! command -v tear >/dev/null 2>&1; then
    echo "tear is missing: cargo install --locked --git https://github.com/anomalyco/tear tear-cli"
    exit 1
fi
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}" tear test tests/tear_host --concurrency 2

forge build

# The trimmed builds are release gates: `media` is the product that ships
# without the *arr pipeline, so it must compile. All builds share target/, whose
# cost forge's store already absorbs.
for feat in "" "media" "media,platform"; do
    echo "check: --no-default-features --features '$feat'"
    forge check --quiet --no-default-features --features "$feat"
done
# rune pin check: every rune git dependency uses the same rev
revs=$(grep -o 'anomalyco/rune", rev = "[0-9a-f]*"' Cargo.toml | sort -u | wc -l)
if [ "$revs" -ne 1 ]; then echo "rune git dependencies must share one rev"; exit 1; fi
# tear pin check: the pbt and host crates stay on one rev
tear_revs=$(grep -h -o 'anomalyco/tear", rev = "[0-9a-f]*"' Cargo.toml tests/tear_host/Cargo.toml | sort -u | wc -l)
if [ "$tear_revs" -ne 1 ]; then echo "tear git dependencies must share one rev"; exit 1; fi
echo "check.sh OK"
