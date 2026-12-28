# Flashcards SDK release checks

Use the [shared publishing workflow](../RELEASING.md) for `manatan-flashcards-sdk`.
Keep the `manatan:srs` WIT protocol compatible with the host. The published
SDK and [dashboard starter](../../examples/study-panel/) can be used independently
of this workspace.

## Local verification

```sh
cargo check --workspace --locked
cargo test --workspace --locked
cargo package -p manatan-flashcards-sdk --allow-dirty
cargo build -p study-panel --target wasm32-unknown-unknown --release --locked
wasm-tools component new target/wasm32-unknown-unknown/release/study_panel.wasm -o target/study-panel.wasm
wasm-tools validate --features component-model target/study-panel.wasm
zip -j target/study-panel.manatancards examples/study-panel/manifest.json target/study-panel.wasm
```

Inspect `cargo package -p manatan-flashcards-sdk --list --allow-dirty`: it must contain
`wit/world.wit`, `README.md`, `LICENSE`, and the Rust source. Verification must
build the extracted package, not just the workspace. Do not skip verification.
The local dirty flag allows review without committing the owner's work;
release provenance must be reviewed before an actual upload.

## Before requesting approval

Test the packaged example in the intended Manatan Flashcards release: install,
permission consent, render, restart, disable, and uninstall. Check both allowed
and denied capabilities and the intended platforms. Compare the component's
WIT with the host's exact contract. Preserve compatibility protocol names and
third-party credits. Review package contents and license notices.
