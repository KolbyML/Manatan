# Pronunciation lookup

This native Rust starter prints the selected clip ID and byte count from an
existing pack. It does not modify the pack. With stable Rust installed, run

```sh
cargo run -- voices.manatanaudio 雪 ゆき
```

Replace the path and search term with your own. Omit the reading to look up
the expression alone. To make a pack first, see the
[CLI guide](https://github.com/KolbyML/Manatan/blob/master/crates/manatan-audio-sdk/README.md#build-and-inspect-a-pack).

[API reference](https://docs.rs/manatan-audio-sdk/latest/manatan_audio_sdk/)
