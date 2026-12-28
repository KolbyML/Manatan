# Developing with Manatan

Choose the SDK for your project. Each crate has its own version and includes
its license. The two WebAssembly contracts are independent of the native
audio library.

| Project | Start here | Contract |
| --- | --- | --- |
| Manga, video or novel extension | [Authoring](extensions/AUTHORING.md) · [Porting](extensions/PORTING.md) | [Package format](extensions/FORMAT.md) · [WIT](../crates/manatan-sdk/wit/world.wit) |
| Flashcards extension | [Authoring](flashcards/AUTHORING.md) · [Capabilities](flashcards/CAPABILITIES.md) | [WIT](../crates/manatan-flashcards-sdk/wit/world.wit) |
| Pronunciation library | [Rust and CLI](../crates/manatan-audio-sdk/README.md) | [Audio pack v2](mnaudio/FORMAT.md) |

## Local checks

Run from the repository root with stable Rust installed.

```sh
cargo test --workspace --locked
rustup target add wasm32-unknown-unknown
cargo install wasm-tools --locked
bash scripts/check-components.sh
bash scripts/check-starters.sh
```

The [offline catalog](../examples/paper-trail) demonstrates discovery and
search with one title and no chapters. The [dashboard](../examples/study-panel)
displays a collection count. Both examples compile against the local SDKs.
The component check outputs two components in `target/components`.
The starter check needs zip and unzip. It builds all three [standalone projects](../examples/)
against crates.io in a temporary directory and writes ZIPs to `target/starters/`. To install a media
component, follow the manifest and signing steps in the authoring guide.
Flashcards feed and catalog publication remain in the
[distribution repository](https://github.com/KolbyML/Manatan-Flashcards).

See [Publishing one SDK](RELEASING.md) for release verification and approval.

## Running a release

For Docker, download [docker-compose.yml](../docker-compose.yml) into an empty
directory. Review the ports and data mounts before starting the services.
The configuration publishes ports on the host, so restrict access to trusted
clients. The permissions service changes ownership under `./data` to UID and
GID 1000.

```sh
docker compose pull
docker compose up -d
docker compose logs -f manatan
```

Open <http://localhost:4567>. Use `docker compose down` to stop the services.
The [Dockerfile](../Dockerfile) expects release archives supplied by the
[Docker workflow](../.github/workflows/docker.yml). The [Flatpak guide](../packaging/flatpak/README.md)
covers Linux installation and repository maintenance. Neither package requires
the application source tree.
