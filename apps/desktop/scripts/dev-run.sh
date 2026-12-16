#!/bin/sh
# Runs the desktop app against the development backend, with the development driver on
# (src/dev.rs, D-0285): a real core, a data directory of its own, driven from a script.
#
#   apps/desktop/scripts/dev-run.sh <run-dir>
#
# <run-dir> holds this copy's data (data/), the link code it shows (link-code), the driver's
# files (drive/commands, drive/results, screenshots, trees) and its log (app.log).
# SONGBIRD_DEV_ROOT names the checkout whose backend is running (its target/dev-tls/
# endpoint.json is read); it defaults to this checkout. Build first:
#   eval "$(scripts/fetch-libwebrtc.sh mac-arm64-release)"
#   (cd apps/desktop && cargo build --features dev-shots --bin songbird)
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
root=${SONGBIRD_DEV_ROOT:-$(cd "$here/../.." && pwd)}
run=${1:?usage: dev-run.sh <run-dir>}
mkdir -p "$run/data" "$run/drive"
touch "$run/drive/commands" "$run/drive/results"
export SONGBIRD_DEV_ENDPOINT="$root/target/dev-tls/endpoint.json"
export SONGBIRD_DEV_FILE_VAULT_KEY=1
export SONGBIRD_DATA_DIR="$run/data"
export SONGBIRD_DEV_LINK_CODE_FILE="$run/link-code"
export SONGBIRD_DEV_DRIVER="$run/drive"
exec "$here/target/debug/songbird" > "$run/app.log" 2>&1
