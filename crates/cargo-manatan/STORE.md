# Manatan Store format

Authors run `cargo manatan store publish` for a catalog or `cargo manatan publish` for a standalone project and share `https://OWNER.github.io/REPO/`. The repository is the source. A standalone release describes one project. A catalog release points to independent versioned projects. A new version replaces the latest listing without changing the link or the installed project identity.

## Discovery and updates

1. Resolve the repository to `https://github.com/OWNER/REPO/releases/latest/download/store.mns`.
2. Read the release and its optional listing in one request. Images, previews, packages and audio parts live outside the index.
3. Check the kind and project identity against the saved subscription. Compare stable versions numerically. Media updates also require an increasing version code.
4. Resolve assets against the reviewed release tag. Verify sizes and hashes before installation and apply the handler’s approval policy. A checksum alone does not establish publisher identity.

Only a missing binary file (HTTP 404) permits discovery through the previous metadata files. Publishers still ship those files for older clients and saved Browse links. Stop on corruption, unknown requirements or other HTTP failures. A retry must never replace a failed review with a different release.

## Multi-project discovery

A schema 2 root file uses the same MNS1 framing as standalone project files. It contains `name`, `description`, an optional content-hashed `icon`, and up to 1,000 summaries in `projects`. The byte and complexity limits below apply to the entire file. An optional `discord` holds a `https://discord.gg/` or `https://discord.com/invite/` link that readers may offer beside the store. Ignore any other address. An optional `site` holds the HTTPS address of the storefront, ending with a slash. Readers may share it and `site + "projects/ID/"`, but must never use it to locate metadata or packages. The repository owner identifies the publisher of the catalog. Each signed package retains its own publisher identity.

Each summary carries a stable unique `id`, registered `kind`, `name`, stable `version`, preview fields and `metadataHash`. Media summaries include the matching Browse entry. The app downloads full metadata only for a project being viewed or updated. Resolve it at `releases/download/ID-vVERSION/store.mns` in the same repository. Check the complete file against `metadataHash` before parsing and match the ID, type and version before installation.

Project metadata uses schema 1. Catalog audio projects add an explicit ID and name, so two packs can have the same version without sharing a release tag. Each update downloads the selected package or audio pack in full. The root catalog is refreshed as a whole.

## Wire contract

The first four bytes are ASCII `MNS1`, followed by a gzip member containing one MessagePack map. Serve it as `application/octet-stream` without an HTTP content encoding. Both the complete file and the inflated payload are limited to 1 MiB each.

Use unique UTF-8 string keys. Values may be maps, arrays, UTF-8 strings, booleans, nil or integers from 0 through 2⁶³ − 1 encoded with positive fixint or unsigned integer markers. Sizes are bytes. Writers allow 50,000 values including keys and a maximum nesting depth of 32 from the root at depth zero.

| Field | Meaning |
| --- | --- |
| `schema` | Integer 1 for project details |
| `kind` | Registered repository type |
| `version` | Stable three-component version |
| `size`, `sha256` | Complete asset length and lowercase hex digest |
| `store` | Optional listing and references to separate preview assets |
| `required` | Optional array of mandatory feature identifiers. Currently empty or absent |

**Media and flashcard extensions** carry `id`, `name` and `filename`. Media also carries `versionCode`, `publisherId`, `publisherPublicKey` and a single matching Browse entry in `catalog`. The entry includes sources and a versioned package URL. The release tag is `ID-vVERSION`.

**Dictionaries** carry `id`, `name` and `filename` for one Yomitan archive. `name` is the title in the archive’s `index.json`. IDs only need to be unique within a store. `store.license` is optional display text. The release tag is `ID-vVERSION`.

**Audio** carries `packId`, `clips` and ordered `parts`. Each part has a name, byte size and digest. The sizes must sum to the complete asset size. Standalone audio uses `audio-vVERSION`. Catalog audio uses `ID-vVERSION`.

## Links

`manatan://add-repo?creation=OWNER%2FREPO` opens the review for a repository. Add `&project=ID` to continue to one project in a catalog. Older apps ignore the extra value and open the store. A pasted `https://OWNER.github.io/REPO/` address resolves to the same repository after the app confirms that a store exists there. Each storefront page also names its repository in a `manatan-store` meta tag.

## Extending the format

Add optional fields without changing the schema. Readers ignore unfamiliar optional fields. If ignoring a field would change installation, trust or update behavior, declare a required feature. Older readers must reject unsupported requirements. Change the schema for incompatible semantics and the magic for incompatible framing. Never repurpose an existing kind.

Register new kinds in [the registry](src/registry.rs), implement their package checks and publishing path, and ship a corresponding reviewed app handler. Use `cargo manatan store types --json` for tooling. A repository cannot define its own installer or permissions. Decks remain centrally hosted.

### Include other stores on the website

Set `additionalStores` in `manatan-store.json` to offer one combined setup link on the front page. For example,

```json
{
  "additionalStores": [
    {"name":"Books", "url":"https://books.example.org/index.json", "media":["manga"], "iconUrl":"https://books.example.org/icon.png"},
    {"name":"Shows", "url":"https://shows.example.org/index.json", "media":["video"], "iconUrl":"https://shows.example.org/icon.png"}
  ]
}
```

Each of up to 12 additional stores needs a distinct HTTPS index URL, a name, an HTTPS icon URL and one or more of `manga`, `video` and `novel`. Browsers load the icons from the specified origins without a referrer. Use a direct image address. The combined link includes the primary store for all three media. Users can also copy each index separately. Individual project links and the signed catalog remain independent of this website setting. A mirror must serve its own contact metadata and preserve upstream signing keys and absolute package URLs.

### Forward an existing manga or video catalog

Run `cargo manatan store forward forward.json --out public/books` to create
`public/books/store.mns` from a descriptor like this one. Replace the example
fingerprint with the upstream repository's published `signingKey`.

```json
{
  "name": "Books",
  "media": "manga",
  "forward": "https://raw.githubusercontent.com/example/books/repo/index.pb",
  "signingKey": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "site": "https://example.org/library/",
  "discord": "https://discord.gg/willow"
}
```

Host each output in its own directory. Use its full HTTPS address as a
`mangaUrl` or `videoUrl` in the combined setup link, or as the corresponding
`additionalStores` URL. Keep the main store unchanged. Older readers do not
understand this frame, so retain their original index links.

Schema 3 is an MNS1 frame with exactly the six fields above and `schema: 3`.
It references one GitHub raw `index.pb` or `index.json` with an inline list.
Readers fetch it directly on refresh, without redirects or recursive forwarding.
They check the declared upstream fingerprint before using entries. A matching
index field alone does not authenticate packages. Existing package verification
and platform restrictions still apply. Missing or changed fingerprints, an
unavailable upstream and invalid frames fail the refresh. Relative resources
resolve against the upstream index. Website and Discord come from the frame.
Copy Link shares the address used to load the frame. The descriptor contains
no packages, account credentials or private keys.
