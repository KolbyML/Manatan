# Authoring `.manatanext` extensions

[Standalone starter](../../examples/paper-trail/) · [Rust API](https://docs.rs/manatan-sdk/latest/manatan_sdk/)

For scaffolding, packaging and publishing, see the [Cargo CLI guide](../../crates/cargo-manatan/). The steps below cover the manual workflow.

## Toolchain

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-tools
```

Guests target `wasm32-unknown-unknown`, not WASI. Use the SDK's host
capabilities instead of `std::fs`, sockets, subprocesses, or ambient clock and
randomness.

## Create a source crate

Add the SDK and serialization support:

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
manatan-sdk = "2.1.1"
serde_json = "1"
```

Implement one of these traits:

- `MangaSource`: popular/latest/search, details, chapters, pages
- `VideoSource`: popular/latest/search, details, episodes, streams, optional
  seasons and hoster resolution
- `NovelSource`: popular/latest/search, details, chapters, text/html, optional
  paginated chapters

The core methods use one media-neutral `CatalogItem`. Optional methods have
safe defaults. Register sources once:

```rust,ignore
manatan_sdk::export_extension!(
    manatan_sdk::Extension::new()
        .manga("manga-a", MangaA::default())
        .manga("manga-b", MangaB::default())
);
```

Every registry id must exactly match one `sources[].id` in the manifest.

## Sequential media ordering

`MangaSource::chapters`, `VideoSource::episodes`, and
`NovelSource::chapters` return entries newest-first. This follows the source
ordering convention used by Mihon: list position is extension output, while
the canonical persisted source position belongs to the host.

There is no oldest-first variant and no extension-authored `source_order`.
Reverse an oldest-first website response before returning it. For paginated
novels, page 1 begins with the newest entries and every subsequent page moves
toward older entries. The host concatenates pages before assigning canonical
positions. `chapter_number`, `volume_number`, `episode_number`, and
`season_number` are descriptive metadata; they are not ordering indexes.

## HTTP and parsing

`client::Client` sends requests through the app's permission-checked HTTP
stack and returns bytes, text, or deserialized JSON. `html` re-exports
`scraper`'s `Html`, `Selector`, and `ElementRef`, plus helpers for text,
attributes, absolute URLs, and selectors.

```rust,ignore
let response = manatan_sdk::client::Client::browser()
    .cookies_for("https://example.com")
    .get("https://example.com/popular")
    .send()?
    .error_for_status()?;
let document = manatan_sdk::html::document(response.text()?);
```

For large documents, declare `html.select.v1` in `permissions.services` and
use `html::select` to run a bounded batch of CSS selectors in the native host.
Each query can extract text, inner or outer HTML, or an attribute from the
match or its first matching descendant. This avoids building a full DOM in an
interpreted guest while keeping selectors and parsing decisions inside the
extension.

Requests may set `timeout_ms`, `redirect_policy("follow" | "manual" |
"error")`, and `max_body_bytes`. Use `Client::send_many` for
parallel hoster extraction; batches are bounded by the host.
`RequestBuilder::multipart` and `MultipartPart` replace OkHttp multipart
bodies without granting socket access to the guest.

Use `RequestBuilder::rate_limit(key, minimum_interval_ms)` for site request
queues. The host scopes the key to the source and coordinates it across calls
and component instances; `runtime::sleep` alone only delays the current call.

Request `cookies: true` when using `cookies_for`. Raw `Cookie` headers are not
accepted; this prevents a component from bypassing cookie scoping.

For JavaScript-rendered or challenge-protected sites, request `webview: true`
and use `browser::open`/`browser::extract` with `WebViewRequest` or
`WebViewExtractRequest`. The public models cover load/DOM/network-idle waits,
selector/URL/script/event waits, preload and result scripts, HTML, cookie sync,
and bounded request/event capture. WebView access may be unavailable on
headless hosts, so sources should prefer HTTP and degrade cleanly.
The native provider enforces `permissions.network.allow` for the main frame,
redirects, iframes, and subresources. Extension scripts receive results through
a data-only console envelope; no Java/Kotlin object is exposed to page script.

Use `WebViewSession` when a challenge or login spans calls. Persistent session
state is owned by Manatan and isolated by package, source, profile id, and web
origin; it does not depend on a platform WebView's global data store. Use
`clear` for logout, and `initialStorage` only when importing known state for a
specific serialized origin. Cookies remain in the permission-checked cookie
jar and still require `cookies: true` plus `cookieUrl`.

For ordinary Cloudflare challenge pages, prefer the SDK's bounded HTTP-first
policy instead of writing a site-specific WebView flow:

```rust,ignore
let challenge = BrowserChallengePolicy::cloudflare("https://example.com");
let response = Client::browser()
    .get("https://example.com/api/items")
    .send_with_challenge(&challenge)?
    .error_for_status()?;
```

The policy opens a persistent, source-isolated host WebView only for a 403 or
503 response that has a Cloudflare server header and recognized challenge DOM
markers. It then retries the identical permission-checked request once with
host-managed cookies. Geo-blocks and ordinary HTTP errors are not treated as
challenges. Sources using this policy must request both `cookies: true` and
`webview: true`; they do not need `javascript: true` because no downloaded or
package-provided program is evaluated by the JavaScript asset service.

Catalog covers, banners, chapter/episode thumbnails, alternate covers, and
novel block images use `ImageRequest`. This lets protected artwork carry a
GET or POST method, headers, optional body, and an explicit cookie scope while
the host continues to enforce network and cookie permissions. Use `ImageRequest::get`
for ordinary images; never place a raw `Cookie` header in artwork metadata.
For images embedded in `NovelText.html`, set `baseUrl` for relative paths and
set `imageContext` when the images share headers or a cookie scope. Manatan
rewrites `src`/common lazy-image attributes through the same protected artwork
path. Prefer typed image blocks when image requests differ within a chapter.

Torrent-backed EPUB sources must return a typed `NovelResource::TorrentEpub`
on both `NovelChapter.resource` and the deferred `NovelText.resource`. Declare
`novel::TORRENT_EPUB_CAPABILITY`, `novel::TORRENT_METAINFO_SERVICE`, and
`novel::TORRENT_EPUB_COVER_SERVICE` in the manifest. The descriptor identifies
one immutable file by info hash, file index, exact torrent path, and optional
length. The extension may inspect `.torrent` metadata, but the host alone owns
payload download, verification, resumable partial files, EPUB parsing, cache
removal, and platform policy. Use `NovelResource::epub_cover_request` for lazy
embedded cover artwork; it never downloads an EPUB while browsing.

Filters are typed and keyed. `MultiSelect` values are the selected option
`value` strings (not labels or UI indexes), which keeps the same request shape
on every Manatan platform. Search receives a JSON object keyed by filter id:
selects contain an option value, multi-selects an array of values, tri-state is
`0` (ignore), `1` (include), or `2` (exclude), sort contains `index`, `value`,
and `ascending`, and groups contain a nested object keyed by child id.
Represent an include/exclude checkbox set as a `Group` of `TriState` children,
one child per option. Put reader-specific styles in `NovelText.css`; arbitrary
extension scripts are never injected into the reader UI.

For pure token/deobfuscation scripts, declare each script in `assets`, request
`javascript: true`, and use `javascript::evaluate` with the asset paths. This
is lighter than a WebView, shares one isolated context across the packaged
scripts, and is loop-bounded. Read a global value or call a packaged global
function with the typed `Invocation` enum; source-text expressions are not an
input. Arbitrary or downloaded script text cannot be passed to the service.
Site JavaScript belongs in an origin-scoped
WebView; source algorithms should otherwise be written in Rust. Use
`runtime::sleep` for source-required challenge delays rather than a guest
thread.

## Persistent state

`storage::{get,set,delete,list}` stores JSON values in a source-scoped host
store. Request `storage: true`. Use stable namespaces and keys; do not store
credentials unless the source genuinely requires them.

The host supplies configured source preferences on every operation. Read them
with `context::preferences()`, `context::preference_value(key)`, or the typed
`context::preference::<T>(key)` helper. `context::source_id()` identifies the
source currently handling the call.

For explicit account flows, implement `authentication_status`, `authenticate`,
and `logout`, then set the manifest `authentication` capability. Credentials
are an extensible JSON map so username/password, API-key, two-factor, and
device-code sites share the same operation convention. Do not log credentials.
If user interaction is required, return an `AuthenticationAction::Form`,
`WebView`, or `ExternalBrowser` step. A WebView step uses a source-local
persistent profile, syncs only permission-scoped cookies, may declare safe
auto-close conditions, and must remain manually closable for challenge flows.
After the step completes, the host calls `authenticate` again with collected
form values or an empty interactive request so the source can verify success.

Every source trait also has a `dispatch` hook for future or site-specific
operations such as comments and server-side bookmarks. Use a namespaced
operation name and additive request/response JSON; this path is what prevents
new optional source features from requiring a WIT revision. Advertise these
names in `sources[].capabilities.operations`. command ports should use
`commands.describe` to return their current input definitions and keep command
values in the request JSON for the operation they affect.

## Assets and binary processing

Declare scripts, fonts, lookup tables, or inner Wasm binaries in
`manifest.assets`, request `assets: true`, then read them with
`assets::{list,read}`. Asset paths are normalized and optional SHA-256 digests
are verified during installation. JavaScript assets always require SHA-256.
Small immutable data can still be embedded
with normal Rust `include_bytes!`.

Image interceptors implement `process_page_image`.
non-standard segment transforms implement `process_resource`. Both callbacks
receive typed bytes and should return `None` when no change is necessary.
Prefer declarative `SegmentProcessing` rules for fixed-prefix stripping and
media-offset detection so the host can keep the resource streaming.

Future high-cost helpers use `services::invoke` or
`services::invoke_binary`. Declare the service name in `permissions.services`
and check `services::is_available` before relying on it.

Inline content uses `NovelText.blocks`. Manga data URIs use
`PageContent::Inline`; decrypted subtitles use `MediaTrack.inline_data` or
`inline_base64`.

## Build the component

```sh
cargo build --release --target wasm32-unknown-unknown
wasm-tools component new \
  target/wasm32-unknown-unknown/release/my_source.wasm \
  -o my-source.wasm
wasm-tools validate --features component-model my-source.wasm
wasm-tools component wit my-source.wasm
```

The final inspection must export `manatan:extensions/guest@2.0.0`; any host
interfaces retained by the component must also be from
`manatan:extensions@2.0.0`. Unused imports may be removed during component
generation. A core Wasm module is not installable; Manatan validates and
instantiates the component contract before writing the package.

## Manifest and package

```json
{
  "schemaVersion": 2,
  "id": "com.example.my-source",
  "name": "My Source",
  "version": "1.0.0",
  "versionCode": 1,
  "apiVersion": 2,
  "wasm": "my-source.wasm",
  "contentType": "manga",
  "publisher": {
    "id": "com.example",
    "publicKey": "<64 lowercase hexadecimal characters>",
    "signature": "<128 lowercase hexadecimal characters>"
  },
  "description": "Example source",
  "author": "you",
  "license": "MIT",
  "permissions": {
    "network": { "allow": ["https://example.com"] },
    "cookies": false,
    "storage": false,
    "assets": false,
    "javascript": false,
    "services": [],
    "webview": false
  },
  "sources": [{
    "id": "my-source",
    "name": "My Source",
    "lang": "en",
    "baseUrl": "https://example.com",
    "contentType": "manga",
    "contentRating": "safe",
    "capabilities": {
      "search": true,
      "latest": true,
      "filters": false,
      "preferences": false,
      "home": false,
      "urlResolution": true
    }
  }]
}
```

Generate and retain one Ed25519 signing key per publisher. Build the signature
input with `manifest::package_signature_payload`, sign it with that key, and
write the lowercase hexadecimal signature to `publisher.signature` before
creating the final ZIP. Never commit the private key. Repository metadata must
publish the same publisher id and public key so Manatan can reject repository
substitution and publisher changes during updates.

An asset declaration is separate from the icon:

```json
"assets": [{
  "path": "assets/deobfuscator.js",
  "mimeType": "text/javascript",
  "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
}]
```

A proxy stream with prefixed or disguised media segments can express its
processing behavior without opening a local server:

```rust,ignore
stream.requires_proxy = true;
stream.segment_processing = Some(SegmentProcessing {
    rewrite_playlist: true,
    cookies: true,
    rules: vec![
        SegmentRule {
            host_patterns: vec!["*.media.example".into(), "cdn.example".into()],
            resource_types: vec![MediaResourceKind::Segment],
            strip_prefix_bytes: Some(252),
            ..Default::default()
        },
        SegmentRule {
            resource_types: vec![MediaResourceKind::Segment],
            auto_detect_media_offset: true,
            probe_bytes: Some(4096),
            ..Default::default()
        },
    ],
    ..Default::default()
});
```

Package the component plus every declared asset:

```sh
zip my-source.manatanext manifest.json my-source.wasm assets/deobfuscator.js icon.png
```

Do not rename a legacy package. `.manatan` used a different core-module ABI;
the source must be rebuilt against this SDK and componentized.

### Optional refresh and playback operations

Advertise each implemented operation in `sources[].capabilities.operations`.
The host keeps the existing calls for packages that omit these capabilities.

- `manga.refresh`, `video.refresh-episodes`, and `video.refresh-seasons` can
  return details and entries from one call. Omitted results keep stored data,
  while an empty entries array is an explicit empty result.
- `manga.normalize-chapter` updates a chapter before the host saves it.
  `prepare_chapter` still runs when opening pages.
- `manga.resolve-page-request` can return a full `ImageRequest` for a lazy page.
  The legacy image resolver remains available.
- `video.related` returns named groups of related catalog items.
- `video.resolve-stream` resolves a selected entry with an empty URL and no
  torrent descriptor. Put source-specific resolver state on the stream.
- `video.seek-previews` returns sprite requests and timed pixel rectangles for
  the selected stream. The host fetches and displays the frames.
- Use `SOURCE_MEMO_KEY` in a model's `extra` map for source-private JSON objects.
  The host may store a source-scoped reference and restore the memo on later
  calls. Regular `extra` fields remain suitable for public metadata.
- Video sources can request `services::TORRENT_METAINFO` permission to inspect
  downloaded metainfo with `services::inspect_torrent`. Use the inspected
  info hash and exact file index in the selected stream's torrent descriptor.
