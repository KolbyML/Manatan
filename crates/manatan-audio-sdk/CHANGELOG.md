# Audio SDK changes

## 0.2.0

- Name packs `.manatanaudio`. Opening, building and upgrading a pack by path now requires that extension. Rename an existing `.mnaudio` file to use it, its contents are unchanged. `AudioPack::from_file` accepts any filename.

## 0.1.1

- Open a pack from an owned file with `AudioPack::from_file`, including duplicated document descriptors.
- Verify original legacy and indexed packs against frozen WebM inputs on every test run.

## 0.1.0

- Read, validate, search and extract pronunciation packs. Build indexed packs from SQLite or a JSON manifest and upgrade older packs without re-encoding clips.
- Include the `mnaudio` command-line tool.
