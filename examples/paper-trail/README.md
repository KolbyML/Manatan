# Offline media catalog

This starter lists one fictional title and supports search without network access.
It intentionally returns no chapters or pages. Replace the catalog and implement
the chapter and page methods for your own project.

From this directory with stable Rust installed, run

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-tools --locked
cargo build --target wasm32-unknown-unknown --release --target-dir target
wasm-tools component new target/wasm32-unknown-unknown/release/paper_trail.wasm -o paper-trail.wasm
wasm-tools validate paper-trail.wasm
```

The output is an unsigned component. Copy `manifest.template.json` to
`manifest.json`, choose your own package and publisher IDs, and keep the
source ID in sync with the Rust registration. Follow the
[signing and packaging guide](https://github.com/KolbyML/Manatan/blob/master/docs/extensions/AUTHORING.md#manifest-and-package)
before installing it. Keep private keys out of the project.

[API reference](https://docs.rs/manatan-sdk/latest/manatan_sdk/)
