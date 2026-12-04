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
