#!/bin/sh
# Run from the repository root. Inspect runtime dependencies only.
set -eu
for service in songbird-api songbird-delivery songbird-push; do
    graph=$(cargo tree --offline --locked --edges normal --prefix none -p "$service")
    if printf '%s\n' "$graph" | grep -Eq '^(openmls(_[^ ]*)?|songbird-groups) '; then
        echo "Legacy MLS dependency in $service" >&2
        exit 1
    fi
    cargo check --offline --locked -p "$service" --bins
done
