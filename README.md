<p align="center"><img src="docs/assets/logo.png" width="64" alt="Manatan logo"></p>

# Manatan

This repository contains the official Manatan SDKs, file format specifications, and packaging for Docker and Flatpak. The application source is maintained separately.

[Website](https://manatan.com) · [Download Manatan](https://manatan.com/download) · [User documentation](https://manatan.com/docs) · [Discord](https://discord.gg/tDAtpPN8KK)

## Developer SDKs

| Rust crate | What you can build | Format |
| --- | --- | --- |
| [manatan-sdk](crates/manatan-sdk) | Manga, video, and novel extensions | `.manatan2` |
| [manatan-flashcards-sdk](crates/manatan-flashcards-sdk) | Dashboard panels, review tools, and study workflows | `.mext` |
| [manatan-audio-sdk](crates/manatan-audio-sdk) | Pronunciation packs from WebM files or SQLite databases | `.mnaudio` |

## Getting started

### Build an extension

Both extension SDKs compile Rust code into WebAssembly components. Start with the [catalog example](examples/paper-trail/src/lib.rs) or the [flashcards dashboard](examples/study-panel/src/lib.rs). With stable Rust installed, run these commands from the repository root.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-tools --locked
bash scripts/check-components.sh
```

The script builds both examples, checks their exported interfaces, and writes the components to `target/components/`. Follow the [media authoring guide](docs/extensions/AUTHORING.md) or [flashcards authoring guide](docs/flashcards/AUTHORING.md) to package your extension for installation.

### Create a pronunciation pack

The audio SDK runs natively. The [audio guide](crates/manatan-audio-sdk/README.md) shows how to describe your recordings in `clips.json`.

```sh
cargo install --locked --path crates/manatan-audio-sdk
mnaudio build clips.json voices.mnaudio
mnaudio validate voices.mnaudio
```

Use the Rust API to look up a recording and extract its original WebM bytes.

```rust
use manatan_audio_sdk::AudioPack;
use std::{error::Error, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let pack = AudioPack::open(Path::new("voices.mnaudio"))?
        .ok_or("Expected a Manatan audio pack")?;
    if let Some(id) = pack.lookup("雪", "ゆき")? {
        let bytes = pack.clip(id)?.ok_or("Missing recording")?;
        println!("Found {} bytes of audio", bytes.len());
    }
    Ok(())
}
```

## Format specifications

- **Media extensions** · [Package format and signing](docs/extensions/FORMAT.md) · [WebAssembly interface](crates/manatan-sdk/wit/world.wit)
- **Flashcards** · [Manifest and packaging](docs/flashcards/AUTHORING.md) · [Permissions](docs/flashcards/CAPABILITIES.md) · [WebAssembly interface](crates/manatan-flashcards-sdk/wit/world.wit)
- **Audio** · [Binary layout, lookup indexes, and backward compatibility](docs/mnaudio/FORMAT.md)

## Self-hosting and packaging

- **Docker** · [Run a release](docs/DEVELOPMENT.md#running-a-release) with [Docker Compose](docker-compose.yml). The [Dockerfile](Dockerfile) packages prebuilt Linux releases.
- **Flatpak** · [Install Manatan](https://kolbyml.github.io/Manatan/) or read the [packaging and repository guide](packaging/flatpak/README.md).

## Repository structure

```text
crates/            Rust SDKs, WebAssembly interfaces, and the audio CLI
examples/          Buildable media and flashcards extensions
docs/              Authoring guides and format specifications
packaging/flatpak/ Flatpak manifest, metadata, and validation tools
scripts/           WebAssembly component checks
.github/workflows/ SDK checks and release automation
```

## Contributing

Run `cargo test --workspace --locked` and `cargo fmt --all --check` before submitting changes. For extension changes, rebuild the example components and check compatibility with the published interfaces. For audio changes, test all supported pack versions. See the [development guide](docs/DEVELOPMENT.md) for the full workflow.

## License

The public SDKs, examples, specifications, developer tools, and packaging scripts are licensed under [MIT](LICENSE).

The Manatan application and server have **no public license**. All rights reserved. The MIT license excludes the Manatan name, logo, and branding. Earlier grants and third-party licenses remain in effect. See [licensing details](LICENSING.md).
