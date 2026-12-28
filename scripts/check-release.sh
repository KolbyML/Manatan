#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
case "$1" in
  manatan-sdk|manatan-flashcards-sdk|manatan-audio-sdk|cargo-manatan) ;;
  *) echo "Unknown SDK" >&2; exit 1 ;;
esac
cargo metadata --format-version 1 --no-deps --locked |
  python3 -c '
import json, sys
name, version = sys.argv[1:]
package = next(p for p in json.load(sys.stdin)["packages"] if p["name"] == name)
if package["version"] != version:
    sys.exit(f"Expected {name} version " + package["version"])
if package["license"] != "MIT":
    sys.exit("Expected an MIT SDK")
print(f"Verified {name} {version}")
' "$1" "$2"
