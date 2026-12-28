#!/bin/sh
set -eu

# Use the release's own terms. Older payloads relied on the original MIT fallback.
id="$FLATPAK_ID"
notice="manatan/share/licenses/$id/manatan/LICENSE"
metadata="$FLATPAK_DEST/share/metainfo/$id.metainfo.xml"
if [ ! -f "$notice" ]; then
    # Limit the historical fallback to versions released under the old manifest.
    version=$(sed -n 's/.*<release version="\([^"]*\)".*/\1/p' "$id.metainfo.xml" | head -n 1)
    notice=LICENSE.manatan
    if printf '%s\n' "$version" | grep -Eq '^[0-9]+[.][0-9]+[.][0-9]+$' &&
        [ "$(printf '%s\n' "$version" 6.4.27 | sort -V | tail -n 1)" = 6.4.27 ]; then
        notice=LICENSE.legacy
    fi
fi
mkdir -p "$FLATPAK_DEST/share/licenses/$id/manatan" "$FLATPAK_DEST/share/metainfo"
install -m 0644 "$notice" "$FLATPAK_DEST/share/licenses/$id/manatan/LICENSE"
install -m 0644 "$id.metainfo.xml" "$metadata"
case "$(head -n 1 "$notice")" in
    "MIT License")
        sed 's|<project_license>.*</project_license>|<project_license>MIT</project_license>|' "$id.metainfo.xml" > "$metadata"
        ;;
    "Manatan application copyright notice") ;;
    *) echo "Unrecognized application license" >&2; exit 1 ;;
esac
