# AGENTS.md

Rules for agents working in this repository.

- Run `./check.sh` before reporting completion.
- Testing uses tear in two places, and both run from `./check.sh`.
    - Pure domain logic (parsers, naming templates, quality scoring, sanitizing) gets a property test in `tests/tear_*_props.rs` with `tear-pbt`; `cargo test` runs it. Model the rule the caller depends on, not a restatement of the code.
    - Changes that add or alter concurrency, background jobs, webhooks, or multi-step state (imports, scans, download queue, SyncPlay) add or extend a tear host model in `tests/tear_host/`. The host drives the real router or functions in-process, and its `check` states an invariant that holds under any interleaving. Run `tear test tests/tear_host --concurrency 2` (install with `cargo install --locked --git https://github.com/anomalyco/tear tear-cli`). Keep the tear git rev identical in `Cargo.toml` and `tests/tear_host/Cargo.toml`.
- Keep changes small and testable.
- Any new parameter worth being in the debug tools must be added there.
- Prefer JSON output for CLI commands used by agents.
- Redact secrets in all debug and config output.
- Feature parity with the copied products is the target: see `docs/parity-progress.md`.
- Interoperability and replacement design is the target: see `docs/interop.md`.
- Feature flags gate optional parts (media, arr, platform). Every new platform and optional module must be added behind a feature flag and stay buildable with `--no-default-features`.
- Any new shared UI component in `ui/src/components.rs` or `rune-kit` usage pattern, or any visual change to an existing one, must be reflected in `ui/src/gallery.rs` (stories; entry point `ui/examples/gallery.rs`, run with `cargo run --example gallery -p onerarrt-ui`). That file is the component book: it must stay the single place to see every shared piece live. The same stories are the web showcase: `scripts/gallery-web.sh` (it also puts the public-domain film beside the page, so the watch story plays it).
- `ui/tests/gallery_golden.rs` pins the gallery layout, colours and labels as JSON goldens. A gallery change that moves or recolours something fails that test: rerun with `RUNE_BLESS=1`, review the diff, and commit the goldens with the code.
- Run [`deslop-please`](https://github.com/deterministic-machines/deslop-please) to check for sloppy code structure.
- Errors flagged by `deslop-please` must be fixed from first principles, don't do mechanical moves to hide them.
    - `module-cycle` & `tangle`: what is the indented layer of abstraction? Which module should be at which layer?
    - `field-leak` & `shallow-module`: Why we have these fields/functions at all? What are the patterns of use? Can they be hidden behind a narrow interface? Don't fix each leak one at a time, fix them holistically.
    - `time-in-test`: what is the test waiting for? Wait for that itself, or pass the clock in and let the test set it.
    - Draw a diagram to help user understand the before and proposed after structure.
