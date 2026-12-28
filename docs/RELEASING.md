# Publishing one SDK

Each SDK and the cargo-manatan CLI has its own version. A push or pull request runs checks only.
The [Publish SDK workflow](../.github/workflows/publish-sdk.yml) is manual.

## Prepare the release

1. Update the selected crate's changelog, version and any affected dependency requirements.
   Run `cargo check --workspace` to refresh `Cargo.lock`. Review the diff.
2. Run the [local checks](DEVELOPMENT.md#local-checks). For interface changes,
   compare the generated WIT with the host contract and test the example in a
   compatible app. For audio changes, check v1 and v2 compatibility.
3. Run `bash scripts/check-release.sh CRATE VERSION` and
   `cargo package --locked -p CRATE --list`, substituting the name and version.
   Check the README, license, source, and WIT files where applicable.
4. Once the reviewed revision is on master, select **Actions → Publish SDK →
   Run workflow**. Choose master, the crate, and its exact version without a
   leading v. Leave **Verify only** selected for the first run.

## Approve and publish

Inspect the verification logs and package contents in the run summary.
Both modes perform a Cargo dry run. To publish, start a second run with
**Verify only** cleared. Review the commit and version
in GitHub before approving the `crates-io` deployment. If master has advanced,
start a fresh run. Published versions cannot be overwritten.

Verify the new version on crates.io and its documentation on docs.rs.
Update the corresponding starter if it needs a newer API. This workflow
does not publish extensions, update the catalog, or release the application.

## Trusted Publishing configuration

Each SDK and the cargo-manatan CLI needs a [crates.io trusted publisher](https://crates.io/docs/trusted-publishing)
for repository `KolbyML/Manatan`, workflow filename `publish-sdk.yml`, and
environment `crates-io`. Restrict that GitHub environment to the master branch
and require owner review. The publish job exchanges GitHub's identity token
for a short-lived Cargo credential. No permanent registry secret is needed.

## Audio CLI distribution

Audio releases require native tests on Linux, Windows and both macOS architectures.
Each runner upgrades a frozen legacy pack, validates both indexed packs and compares
the extracted WebM bytes before uploading the archive and SHA-256 file. A dry run
leaves the artifacts in Actions. After the approved crate is published, the workflow
attaches those same files to a separate `mnaudio-vVERSION` pre-release. GitHub never
marks a pre-release as latest, so app downloads and update checks keep using the
application release.

For a local build, run `cargo build --release --locked --bin mnaudio` and
`python3 scripts/package-cli.py`. The archive and checksum land in `target/cli/`.


## Cargo subcommand

Use `cargo-manatan` as the package name in the publishing workflow. Register
its trusted publisher separately after the initial crates.io release. Test the
packaged CLI with `bash scripts/check-cli.sh`. The script generates four guest
projects and exercises resumable audio publishing with a local GitHub CLI stub.
