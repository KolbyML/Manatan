# Standalone SDK starters

Each folder is a complete Rust project. Pick a starter and follow its README.

| Starter | Try it | API |
| --- | --- | --- |
| [Media catalog](paper-trail/) | Search one offline title and build a WebAssembly component | [manatan-sdk](https://docs.rs/manatan-sdk/latest/manatan_sdk/) |
| [Flashcards dashboard](study-panel/) | Package a read-only dashboard panel as a local extension | [manatan-flashcards-sdk](https://docs.rs/manatan-flashcards-sdk/latest/manatan_flashcards_sdk/) |
| [Audio lookup](audio-lookup/) | Look up a pronunciation and read the clip bytes | [manatan-audio-sdk](https://docs.rs/manatan-audio-sdk/latest/manatan_audio_sdk/) |

## Download one project

Choose a folder name below. Run this in Bash from a new directory outside any
Cargo workspace. The commands fetch only that project's files.

```bash
(
  set -e
  project=paper-trail   # or study-panel or audio-lookup
  base="https://raw.githubusercontent.com/KolbyML/Manatan/master/examples/$project"
  mkdir "$project"
  cd "$project"
  mkdir src
  case "$project" in
    paper-trail) files="src/lib.rs manifest.template.json" ;;
    study-panel) files="src/lib.rs manifest.json" ;;
    audio-lookup) files="src/main.rs" ;;
    *) exit 1 ;;
  esac
  for file in Cargo.toml LICENSE README.md $files; do
    curl -fsSL "$base/$file" -o "$file"
  done
)
```

Alternatively, download the **manatan-starters** artifact from a successful
[SDKs run on master](https://github.com/KolbyML/Manatan/actions/workflows/sdks.yml?query=branch%3Amaster).
Unpack the ZIP for the project you want. Cargo resolves SDK dependencies from
crates.io outside this workspace. Inside the repository, the root Cargo patch
uses local SDKs so contributors can exercise unpublished changes.
