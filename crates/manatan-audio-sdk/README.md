# Manatan Audio SDK

[API reference](https://docs.rs/manatan-audio-sdk/latest/manatan_audio_sdk/) · [Standalone starter](https://github.com/KolbyML/Manatan/tree/master/examples/audio-lookup)

Read v1 and v2 pronunciation packs, build v2 from WebM files or SQLite,
and upgrade a v1 pack without re-encoding its audio. The native Rust library
and the `mnaudio` command work independently of the application.

## Build and inspect a pack

Run `cargo install manatan-audio-sdk --locked` to install the published CLI.
Save a UTF-8 JSON array as `clips.json` next to your WebM files.

```json
[
  {"expression":"雪","reading":"ゆき","source":"Winter","file":"snow.webm","speaker":"A"},
  {"expression":"雪","reading":"ゆき","source":"Winter","file":"snow2.webm","label":"slow"}
]
```

```sh
mnaudio build clips.json winter.mnaudio
mnaudio inspect winter.mnaudio
mnaudio validate winter.mnaudio
mnaudio lookup winter.mnaudio 雪 ゆき
mnaudio extract winter.mnaudio 0 first.webm
```

Each file must be under the manifest directory. Supply a nonempty expression,
source and relative WebM filename. Reading, speaker and label are optional.
Reusing a source and filename creates an alias for the same clip.
Output paths must be new. Validation checks structure, WebM headers,
decompression, key ordering and recording indexes against metadata.
It cannot detect every change to raw audio or guarantee playback.

## Existing libraries

```sh
mnaudio convert library.db converted.mnaudio
mnaudio upgrade original-v1.mnaudio upgraded.mnaudio
```

Conversion reads SQLite tables `android(file, source, data)` and
`entries(expression, reading, source, speaker, display, file)` with row IDs.
Store the WebM bytes in the data column. The pair (source, file) identifies a clip.
The default conversion treats all sources equally. Pass an ordered list to
`convert_with_priority` to reproduce a particular library's selection policy.

## Rust

Add the library with `cargo add manatan-audio-sdk`.

```rust
use manatan_audio_sdk::AudioPack;
use std::path::Path;

fn read(path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let pack = AudioPack::open(path)?.expect("expected an audio pack");
    if let Some(id) = pack.lookup("雪", "ゆき")? {
        let bytes = pack.clip(id)?.expect("valid clip ID");
        println!("{} bytes", bytes.len());
    }
    Ok(())
}
```

Use `indexed_clips` for all matching recordings in v2, or `metadata_reader`
for a streaming export of all entries and clip names in either version.
See the [binary specification](https://github.com/KolbyML/Manatan/blob/master/docs/mnaudio/FORMAT.md).
