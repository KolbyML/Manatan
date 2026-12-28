# Manatan Flashcards extension SDK

[API reference](https://docs.rs/manatan-flashcards-sdk/latest/manatan_flashcards_sdk/) · [Standalone starter](https://github.com/KolbyML/Manatan/tree/master/examples/study-panel) · [Changelog](https://github.com/KolbyML/Manatan/blob/master/crates/manatan-flashcards-sdk/CHANGELOG.md)

Build Manatan Flashcards extensions as WebAssembly components in Rust. Implement
`Extension`, export it with `export_extension!`, and package the component
with a manifest declaring its requested permissions.

Add the SDK with `cargo add manatan-flashcards-sdk`.

```rust,ignore
use manatan_flashcards_sdk::{collection, Extension};

#[derive(Default)]
struct StudyPanel;

impl Extension for StudyPanel {
    fn render(&mut self, surface: String, _context: String) -> String {
        if surface != "dashboard" { return String::new(); }
        format!("<p>You have {} decks.</p>", collection::list_decks().len())
    }
}

manatan_flashcards_sdk::export_extension!(StudyPanel);
```

The crate includes its WIT contract in `wit/world.wit`; no private Manatan
source tree is required. Extensions target `wasm32-unknown-unknown` and are
wrapped into components using `wasm-tools component new`.

Read the [authoring guide](https://github.com/KolbyML/Manatan/blob/master/docs/flashcards/AUTHORING.md)
for the complete build, manifest, and installation workflow. Use only the
capabilities your extension needs, and test against the intended host version
and platform before distribution.

Licensed under MIT. See `LICENSE` in this package.
