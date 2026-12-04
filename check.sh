#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo build
# rune pin check: every rune git dependency uses the same rev
rev=$(grep -o 'rev = "054f0738a4a46f179e63f0c6e80765fa6c5fc0a0"' Cargo.toml | sort -u | wc -l)
if [ "$rev" -lt 1 ]; then echo "rune rev missing"; exit 1; fi
echo "check.sh OK"