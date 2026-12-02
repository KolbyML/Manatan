#!/usr/bin/env bash
set -euo pipefail

# Refresh the indexes on each attempt so a failed download can recover when a
# mirror comes back or its package versions change during publication.
for attempt in 1 2 3; do
    if sudo apt-get update --error-on=any && sudo apt-get install -y "$@"; then
        exit 0
    fi

    printf 'APT package setup failed (attempt %s/3).\n' "$attempt" >&2
    if (( attempt < 3 )); then
        sleep "$((attempt * 5))"
    fi
done

exit 1
