#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-target}"
cargo build --locked --release --target wasm32-unknown-unknown -p paper-trail -p study-panel
mkdir -p "$target/components"
check_component() {
    local name="$1" expected="$2" output="$target/components/$1.wasm"
    wasm-tools component new "$target/wasm32-unknown-unknown/release/${name//-/_}.wasm" -o "$output"
    wasm-tools validate "$output"
    wasm-tools component wit "$output" > "$target/components/$name.wit"
    grep -F "export $expected;" "$target/components/$name.wit"
}
check_component paper-trail manatan:extensions/guest@2.0.0
check_component study-panel manatan:srs/guest@0.1.0
