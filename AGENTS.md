# AGENTS.md

Rules for agents working in this repository.

- Run `./check.sh` before reporting completion.
- Keep changes small and testable.
- Any new parameter worth being in the debug tools must be added there.
- Prefer JSON output for CLI commands used by agents.
- Redact secrets in all debug and config output.
- Feature parity with the copied products is the target: see `docs/parity-progress.md`.
- Interoperability and replacement design is the target: see `docs/interop.md`.
- Feature flags gate optional parts (media, arr, platform). Every new platform and optional module must be added behind a feature flag and stay buildable with `--no-default-features`.
- Any new shared UI component in `ui/src/components.rs` or `rune-kit` usage pattern, or any visual change to an existing one, must be reflected in `ui/examples/gallery.rs` (run with `cargo run --example gallery -p onerarrt-ui`). That file is the component book: it must stay the single place to see every shared piece live.
