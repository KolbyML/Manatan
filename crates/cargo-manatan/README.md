# cargo manatan

Build a Manatan extension or share a pronunciation library or dictionary using Cargo. The CLI includes WebAssembly component tooling and uses your existing GitHub CLI login for publishing.

## Install

From a checkout of [Manatan](https://github.com/KolbyML/Manatan), run these commands with stable Rust.

```sh
cargo install --locked --path crates/cargo-manatan
rustup target add wasm32-unknown-unknown
cargo manatan doctor
```

Audio and dictionary projects can skip the WebAssembly target. Use `cargo manatan --help` or add `--help` to any command.

## Publish a shared project

Use a public GitHub repository for a single project or a whole store. Sign in with `gh auth login`. To create a distribution repository, run `cargo manatan repo OWNER/REPO --public`. Only release assets are uploaded when you publish.

```sh
cargo manatan new my-project
cd my-project
# Edit the starter files and test your changes.
cargo manatan publish --dry-run
cargo manatan publish
```

Choose a project type and enter the GitHub destination when prompted. The CLI saves it in `manatan.json`. Use the flags in the examples below for scripts. Extension authors should increment `version` in `manifest.json` before each release and media authors should also increment `versionCode`. Audio projects choose the next patch version automatically.

**Share** the [website the CLI creates](#your-storefront) at `https://OWNER.github.io/REPO/`. Its install button opens Manatan. You can also share `https://github.com/OWNER/REPO`, which people paste in **More → Stores → Add**. Review the store and choose Add store. Select Install when ready and review any requested permissions.

Stores are hosted entirely on your GitHub account. Manatan doesn’t list or host them.

**Stores → Updates** checks linked projects. Select an update or use **Update all** and review the selection. Existing file imports and gallery installs keep their original workflows. The Flashcards gallery is optional and requires a manual submission.

## Publish a multi-project store

Start in a directory containing your projects. Each project can live in its own source repository. Use an empty public distribution repository for the catalog, or one already managed by these store commands.

```sh
cargo manatan store init --name "My Library" --github OWNER/REPO
cargo manatan store add ./my-extension
cargo manatan store add ./my-flashcards
cargo manatan store add ./my-audio --id voices
cargo manatan store add ./my-dictionary
cargo manatan store publish --dry-run
cargo manatan store publish
```

Share your storefront at `https://OWNER.github.io/REPO/`. Manatan groups all projects under the same source. Each project has its own listing, permissions and updates. Installed audio packs stay separate. Use the project menu to switch the active pack for word lookups.

- **Identity** — edit the store name and description in `manatan-store.json`. Add an optional `store/icon.png` up to 2 MiB beside it. Each member can also have its own artwork and previews.
- **Discord** — add `"discord": "https://discord.gg/CODE"` to `manatan-store.json` to show your server on the store’s website and beside the store in the app.
- **Versions** — change the extension’s `version` in its manifest and increase `versionCode` for media. Audio starts at `1.0.0` in the workspace file. Edit its version there and optionally add a `name`. Keep IDs stable and unique across the whole store.
- **Update one project** — run `cargo manatan store publish --project voices` from the workspace. You can also select its path. The CLI carries forward the other released projects without rebuilding them. A full publish skips unchanged versions. Removing a local entry does not unpublish a remote project.
- **Large packs** — use `--part-mib 512` to adjust the default 1024 MiB part size. If interrupted, repeat the same command with `--resume` using the original inputs and staging directory.
- **Preview** — a dry run works offline and builds the selected local projects in `target/manatan/catalog/store.mns`. It cannot merge the remote catalog. Keep the workspace configuration in version control and exclude build outputs.

GitHub stores immutable versioned project assets in prereleases. The CLI verifies uploads before publishing the catalog as the latest release. Publish from one workspace at a time. Use the store commands for this repository, including for a store that starts with a single project.

## Your storefront

Every publish to GitHub builds a website and hosts it with GitHub Pages. It needs no design work, and the pages use the same generated covers as the app.

- **Store page** with your description, a searchable list of projects and a button that adds the store to Manatan. A standalone project gets a single page.
- **Project pages** at `projects/ID/` with an install button, version details, screenshots, sample cards and recordings from the [optional listing](#optional-store-listing).
- **Sharing** with a preview image for chat apps and social networks, a share button and a QR code for opening the page on a phone.

Run `cargo manatan store preview` in a store or project directory to see the pages before publishing.

The first publish also fills in the repository website, description, `manatan-store` topic and README. It only changes details that are empty, came from an earlier publish or still contain GitHub’s starter README. To add the store section to your own README, include `<!-- manatan-store:start -->` and `<!-- manatan-store:end -->` where you want it.

Pages are pushed to a `gh-pages` branch that the CLI creates. If the repository already uses GitHub Pages or that branch for something else, publishing leaves it alone, reports why and finishes the release. You can add a custom domain in the repository’s Pages settings. Set `"site": false` in `manatan-store.json` or a project’s `manatan.json` to turn the website off.

Creating the site needs Git and administrator access to a public repository. A new site can take a few minutes to appear. If deployment fails, the release still works. For a store, run the publish command again to retry. A standalone project retries with its next version.

## Store format

Each publish builds a [binary store](STORE.md) automatically. Manatan checks the latest release for updates and downloads the selected version’s assets only after review. Artwork and samples are separate downloads.

Run `cargo manatan store types` to see supported project types. Tooling can use `cargo manatan store types --json` to read the local registry. Decks use the central catalog.

## Optional store listing

A project can publish with no extra files. Manatan derives its artwork from the repository and content type, and uses the package name or audio repository name for the title. Every added repository is a separate source. Discover and Installed can show all stores or just one.

Run `cargo manatan store preview` from the project directory to check your website without compiling or uploading. Use `--no-open` to write `target/manatan/preview/index.html` without opening a browser. Sizes and dates appear after publishing.

Add any of these files before `cargo manatan publish`. Keep private material out of this folder. Releases include the original image and recording files, including any embedded metadata.

| Optional path | Purpose |
| --- | --- |
| `store/icon.png` | Square icon, up to 2 MiB |
| `store/banner.png` | Wide cover, ideally 2∶1, up to 2 MiB |
| `store/description.md` | About text, displayed as plain text, up to 4096 bytes |
| `store/screenshots/` | Up to six PNG, JPG, JPEG or WebP images, 2 MiB each |
| `store/previews/` | Audio projects only. Up to three MP3 or WebM samples, 4 MiB each |
| `store/listing.json` | Optional text fields for the product page |

Use lowercase file extensions and number gallery files in display order. Images and samples are pinned to the release by name, size and SHA-256 digest. A preview never runs a publisher’s code.

A flashcard listing can include a sample card. Include both sides or omit both.

```json
{
  "subtitle": "Short practice sessions for everyday vocabulary",
  "language": "English",
  "front": "Past tense of go",
  "back": "Went",
  "notes": "Added a review hint for irregular verbs."
}
```

You can also provide `title`, `voice` and `quality`. Each field accepts up to 300 bytes of text, except `notes` which accepts 4096. The displayed title never changes the package ID or publisher. Keep these files unchanged when resuming an interrupted upload.

## Start an extension

```sh
cargo manatan new my-panel --kind flashcards --author "Your name"
cd my-panel
cargo manatan check
cargo manatan package
cargo manatan publish --gallery --dry-run
```

Edit `src/lib.rs` and `manifest.json`. The manifest controls the installed version. Choose a unique ID and describe the extension before sharing. Test the resulting `.manatancards` using **Extensions → Install from File** in a disposable collection.

| Command | Result |
| --- | --- |
| `check` | Validate project metadata and type-check the Wasm guest |
| `build` | Compile a release component and check its exported interface |
| `package` | Build an installable file and SHA-256 checksum in `target/manatan/` |
| `publish --gallery` | Open the Flashcards gallery. Sign in, choose Publish, select the file and review the listing |
| `publish --github OWNER/REPO` | Create a GitHub release with the archive, checksum and, for media, an index |
| `publish --dry-run` | Prepare files locally and preview the destination without uploading |

Add `--github OWNER/REPO` to `new` to save a destination in `manatan.json`. Then run `cargo manatan publish` from the project directory. Pass `--github` at publish time to override it for a single release.

Use `--project DIR` to target a different directory. Commit Cargo.lock and use `--locked` in CI. Builds can download Rust dependencies.

## Sign a media extension

```sh
cargo manatan new my-library --kind manga --publisher org.example --github OWNER/REPO
cd my-library
cargo manatan package
cargo manatan publish --dry-run
```

Choose `manga`, `video` or `novel`. Replace `org.example` with your own stable publisher ID. The first project creates an Ed25519 key in the user configuration directory under `manatan/keys`. Back up this private file securely. Set `MANATAN_KEY_DIR` to an absolute private directory to use an existing 32-byte key named `PUBLISHER.key`. Keep keys outside project directories.

The CLI signs each `.manatanext` using the matching key. Only the manifest, component, declared assets, icon and optional filters and preferences enter the archive. Test in Manatan and increment both `version` and `versionCode` before each update. The app reads the signed extension listing from the same `store.mns` as Stores.

## Share a dictionary

Publish a dictionary in the Yomitan format with no code. It appears under **Dictionaries** in Stores, and updates keep each person’s dictionary order and settings.

```sh
cargo manatan new my-dictionary --kind dictionary --github OWNER/REPO
cd my-dictionary
# Add your Yomitan dictionary as dictionary.zip
cargo manatan check
cargo manatan publish --dry-run
cargo manatan publish
```

The store shows the title in the dictionary’s own `index.json`. The archive is shared unchanged, needs format 3 with entries at its top level, and can be up to 1023 MiB. Increase `version` in `manifest.json` for each update.

| Field in `manifest.json` | Purpose |
| --- | --- |
| `id`, `version` | Stable project ID and three-part release version |
| `file` | The archive inside the project, `dictionary.zip` by default |
| `description` | Optional. Replaces the description from the archive |
| `license` | Optional. Shown on the project page when you state one |

Only share dictionaries you have permission to distribute.

## Publish audio with one update link

For a standalone audio library, use its own public repository. For multiple packs in one repository, use a store workspace. Run `gh auth login` once. If you need a new public distribution repository, replace OWNER and run `cargo manatan repo OWNER/voices --public`. This creates a README on GitHub. It does not upload your local source tree.

```sh
cargo manatan new voices --kind audio --github OWNER/voices
cd voices
# Add recordings/snow.webm or edit clips.json to point to your recordings.
cargo manatan check
cargo manatan publish --dry-run
```

**Publish each update** with one command after editing your recordings.

```sh
cargo manatan publish
```

The CLI builds and validates your pack, splits it into 1 GiB parts and verifies GitHub's asset digests before making the draft public. The first release is `1.0.0`. Later releases increment the highest stable patch version. The offline preview uses an example version. To test a local file, run `cargo manatan package` and open `target/manatan/audio.manatanaudio`.

**Interrupted upload?** Run `cargo manatan publish --resume` in the same directory. Keep the pending pack under `target/manatan` until the draft is published. The CLI rebuilds the parts from those exact bytes and skips verified uploads.

**Share the repository** with listeners. In the native app, choose **Local Word Audio → Install from Link** and paste `https://github.com/OWNER/voices` or just `OWNER/voices`. Review the publisher, clip count and size before installing. **Check for Updates** finds the latest release from the same repository. Each update downloads the full pack. Keep the settings screen open and allow space for both versions during verification.

### Already have a .manatanaudio file?

Set your own stable version and part size with the standalone command. Remove `--dry-run` to publish. For future updates, choose a higher version and use the same repository.

```sh
cargo manatan audio publish voices.manatanaudio --github OWNER/voices --version 1.0.0 --part-mib 512 --dry-run
```

This command keeps the parts and release metadata in `target/manatan/audio-vVERSION/`. Repeat with the same file and part size plus `--resume` to recover a draft.

### Work with pack files

| Command after `cargo manatan audio` | Result |
| --- | --- |
| `build clips.json voices.manatanaudio` | Build a pack from WebM files |
| `convert library.db voices.manatanaudio` | Convert a SQLite library |
| `upgrade old.manatanaudio new.manatanaudio` | Add lookup indexes to a version 1 pack |
| `inspect voices.manatanaudio` | Show the ID, version, clip count and sources |
| `validate voices.manatanaudio` | Check every recording and index |
| `lookup voices.manatanaudio 雪 ゆき` | Print matching recordings as JSON. The reading is optional |
| `extract voices.manatanaudio 0 clip.webm` | Save one recording by its clip ID |

See the [audio SDK guide](https://github.com/KolbyML/Manatan/tree/master/crates/manatan-audio-sdk#build-and-inspect-a-pack) for the `clips.json` and SQLite layouts.

The current importer supports packs up to 8191 MiB on 64-bit hosts. A 32-bit host or reverse proxy may impose a smaller request limit. Checksums detect transfer errors. Only install from publishers you trust.
