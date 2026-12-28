#!/usr/bin/env bash
# Build from a directory outside the workspace so Cargo uses crates.io.
set -euo pipefail
cd "$(dirname "$0")/.."
out="$(pwd)/target/starters"
mkdir -p "$out"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export CARGO_TARGET_DIR="$work/target"

for project in paper-trail study-panel audio-lookup; do
  (
    cd examples
    zip -q -X "$work/$project.zip" "$project"/{Cargo.toml,LICENSE,README.md,src/*.rs}
    if [[ "$project" != audio-lookup ]]; then
      zip -q -X "$work/$project.zip" "$project"/manifest*.json
    fi
  )
  unzip -q "$work/$project.zip" -d "$work"
  (
    cd "$work/$project"
    if [[ "$project" == audio-lookup ]]; then
      cargo build
    else
      cargo build --release --target wasm32-unknown-unknown
      wasm-tools component new "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/${project//-/_}.wasm" -o "$project.wasm"
      wasm-tools validate "$project.wasm"
      wasm-tools component wit "$project.wasm" > component.wit
      case "$project" in
        paper-trail) grep -F 'export manatan:extensions/guest@2.0.0;' component.wit ;;
        study-panel) grep -F 'export manatan:srs/guest@0.1.0;' component.wit ;;
      esac
    fi
  )
  cp "$work/$project.zip" "$out/"
done
