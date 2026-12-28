# Audio SDK changes

## 0.1.1

- Open a pack from an owned file with `AudioPack::from_file`, including duplicated document descriptors.
- Verify original legacy and indexed packs against frozen WebM inputs on every test run.

## 0.1.0

- Read, validate, search and extract pronunciation packs. Build indexed packs from SQLite or a JSON manifest and upgrade older packs without re-encoding clips.
- Include the `mnaudio` command-line tool.
