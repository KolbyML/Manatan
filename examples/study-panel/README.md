# Flashcards dashboard

This starter displays the deck count on the dashboard. It requests read-only
collection access. From this directory with stable Rust and zip installed, run

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-tools --locked
cargo build --target wasm32-unknown-unknown --release --target-dir target
wasm-tools component new target/wasm32-unknown-unknown/release/study_panel.wasm -o study-panel.wasm
wasm-tools validate study-panel.wasm
zip study-panel.manatancards manifest.json study-panel.wasm LICENSE
```

Test the package in a disposable collection via **Extensions → Install from File**.
Change the ID, author and description before sharing your own build.

[API reference](https://docs.rs/manatan-flashcards-sdk/latest/manatan_flashcards_sdk/) · [Authoring guide](https://github.com/KolbyML/Manatan/blob/master/docs/flashcards/AUTHORING.md)
