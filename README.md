<p align="center">
  <img src="docs/assets/logo.png" width="84" alt="Manatan logo">
</p>

<h1 align="center">Manatan</h1>

<p align="center">
  Build media extensions, flashcard tools, and pronunciation packs for Manatan.
</p>

<p align="center">
  <a href="https://manatan.com"><img src="https://img.shields.io/badge/Website-334155?style=for-the-badge" alt="Manatan website"></a>
  <a href="https://manatan.com/download"><img src="https://img.shields.io/badge/Download-167D56?style=for-the-badge" alt="Download Manatan"></a>
  <a href="https://manatan.com/docs"><img src="https://img.shields.io/badge/User_docs-2266BB?style=for-the-badge" alt="User documentation"></a>
  <a href="https://discord.gg/tDAtpPN8KK"><img src="https://img.shields.io/badge/Join_Discord-5865F2?style=for-the-badge&amp;logo=discord&amp;logoColor=white" alt="Join the Manatan Discord"></a>
</p>

## Choose an SDK

| Rust SDK | What you can build | Guides |
| --- | --- | --- |
| **[manatan-sdk](crates/manatan-sdk)**<br>[![manatan-sdk on crates.io](https://img.shields.io/crates/v/manatan-sdk?color=ca641d&logo=rust&logoColor=white)](https://crates.io/crates/manatan-sdk) | Manga, video, and novel extensions | [Authoring](docs/extensions/AUTHORING.md)<br>[API](https://docs.rs/manatan-sdk/latest/manatan_sdk/) · [Starter](examples/paper-trail/) |
| **[manatan-flashcards-sdk](crates/manatan-flashcards-sdk)**<br>[![manatan-flashcards-sdk on crates.io](https://img.shields.io/crates/v/manatan-flashcards-sdk?color=ca641d&logo=rust&logoColor=white)](https://crates.io/crates/manatan-flashcards-sdk) | Dashboard panels and custom review tools | [Authoring](docs/flashcards/AUTHORING.md)<br>[API](https://docs.rs/manatan-flashcards-sdk/latest/manatan_flashcards_sdk/) · [Starter](examples/study-panel/) |
| **[manatan-audio-sdk](crates/manatan-audio-sdk)**<br>[![manatan-audio-sdk on crates.io](https://img.shields.io/crates/v/manatan-audio-sdk?color=ca641d&logo=rust&logoColor=white)](https://crates.io/crates/manatan-audio-sdk) | Pronunciation packs from WebM files or SQLite databases | [CLI guide](crates/manatan-audio-sdk/README.md)<br>[API](https://docs.rs/manatan-audio-sdk/latest/manatan_audio_sdk/) · [Starter](examples/audio-lookup/) |

[Media changes](crates/manatan-sdk/CHANGELOG.md) · [Flashcards changes](crates/manatan-flashcards-sdk/CHANGELOG.md) · [Audio changes](crates/manatan-audio-sdk/CHANGELOG.md)

## Quick start

**[Build and share with Cargo](crates/cargo-manatan/)**

From the repository root, create an installable Flashcards panel with stable Rust.

```sh
cargo install --locked --path crates/cargo-manatan
rustup target add wasm32-unknown-unknown
cargo manatan new my-panel --kind flashcards
cd my-panel
cargo manatan package
```

Your project gets a store page automatically. You can also [publish multiple projects from all three SDKs in one store](crates/cargo-manatan/#publish-a-multi-project-store). Run `cargo manatan store preview` to preview [optional artwork, screenshots, sample cards and audio](crates/cargo-manatan/#optional-store-listing).

Use [the publishing guide](crates/cargo-manatan/#publish-a-shared-project) to share a GitHub release. In compatible native builds, paste its repository into **More → Stores → Add** to install it and check for updates.

[Sign a media extension](crates/cargo-manatan/#sign-a-media-extension) · [Share audio packs with one update link](crates/cargo-manatan/#publish-audio-with-one-update-link)

[Download a standalone starter](examples/README.md#download-one-project) to build with the published SDKs without cloning this repository.

<details>
<summary><strong>Build the media and flashcards examples</strong></summary>

With stable Rust installed, run these commands from the repository root.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-tools --locked
bash scripts/check-components.sh
```

The script builds both WebAssembly components, verifies their exported interfaces, and writes them to `target/components/`.

</details>

<details>
<summary><strong>Create and validate a pronunciation pack</strong></summary>

Download a [prebuilt CLI](crates/manatan-audio-sdk/README.md#install-the-cli) or install it from crates.io. Put your WebM files beside a [recording manifest](crates/manatan-audio-sdk/README.md#build-and-inspect-a-pack) named `clips.json`.

```sh
cargo install manatan-audio-sdk --locked
mnaudio build clips.json voices.manatanaudio
mnaudio validate voices.manatanaudio
```

</details>

<details>
<summary><strong>Look up a recording in Rust</strong></summary>

Run `cargo add manatan-audio-sdk` in your Rust project. This example reads the original WebM bytes for 雪 from `voices.manatanaudio`.

```rust
use manatan_audio_sdk::AudioPack;
use std::{error::Error, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let pack = AudioPack::open(Path::new("voices.manatanaudio"))?
        .ok_or("Expected a Manatan audio pack")?;
    if let Some(id) = pack.lookup("雪", "ゆき")? {
        let bytes = pack.clip(id)?.ok_or("Missing recording")?;
        println!("Found {} bytes of audio", bytes.len());
    }
    Ok(())
}
```

</details>

## Format specifications

| Format | Reference |
| --- | --- |
| `.manatanext` | [Package format and signing](docs/extensions/FORMAT.md) · [WebAssembly interface](crates/manatan-sdk/wit/world.wit) |
| `.manatancards` | [Manifest and packaging](docs/flashcards/AUTHORING.md) · [Permissions](docs/flashcards/CAPABILITIES.md) · [WebAssembly interface](crates/manatan-flashcards-sdk/wit/world.wit) |
| `.manatanaudio` | [Binary layout, lookup indexes, and compatibility](docs/mnaudio/FORMAT.md) |

## Self-hosting and packaging

**Docker** · [Run the server](docs/DEVELOPMENT.md#running-a-release) · [Compose file](docker-compose.yml) · [Dockerfile](Dockerfile)

**Flatpak** · [Install on Linux](https://kolbyml.github.io/Manatan/) · [Packaging guide](packaging/flatpak/README.md)

## Contributing

[Development guide](docs/DEVELOPMENT.md) · [SDK releases](docs/RELEASING.md)

The public workspace contains the SDKs and packaging tools. The application source is maintained separately.

- **All changes** — Run `cargo test --workspace --locked` and `cargo fmt --all --check`.
- **Extensions** — Rebuild the examples and verify the published WebAssembly interfaces.
- **Audio** — Test all supported pack versions.

<details>
<summary><strong>Repository layout</strong></summary>

```text
crates/            Rust SDKs, WebAssembly interfaces, and the audio CLI
examples/          Buildable media and flashcards extensions
docs/              Authoring guides and format specifications
packaging/flatpak/ Flatpak manifest, metadata, and validation tools
scripts/           WebAssembly component checks
.github/workflows/ SDK checks and release automation
```

</details>

## License

The public SDKs, examples, specifications, developer tools, and packaging scripts are licensed under [MIT](LICENSE).

The Manatan application and server have **no public license**. All rights reserved. The MIT license excludes the Manatan name, logo, and branding. Earlier grants and third-party licenses remain in effect. See [licensing details](LICENSING.md).
