#!/usr/bin/env bash
# Verify vault creation, a second upload and recovery on disposable clients.
# Arguments: private dev-tls directory, fresh two-line invitation file.
# Run on a Mac with the isolated backend from dev-app-backend.sh --lan.
set -euo pipefail
umask 077
root=$(cd "$(dirname "$0")/.." && pwd)
tls=$(cd "${1:?dev-tls directory required}" && pwd)
invites=${2:?two local test invitations required}
export SONGBIRD_TEST_PINNED_BACKUP="$(cd "$(dirname "$invites")" && pwd)/$(basename "$invites")"
test -s "$SONGBIRD_TEST_PINNED_BACKUP"
cd "$root"
public=$(scripts/dev-backup-key.sh "$tls")
export SONGBIRD_DEV_TOKEN_KEY="$public"
endpoint=$(cat "$tls/endpoint.json")
export SONGBIRD_DEV_ENDPOINT="$endpoint"
eval "$(scripts/fetch-libwebrtc.sh mac-arm64-release)"
cd crates/songbird-ffi
cargo test --locked --config 'profile.test.package.songbird-session.debug-assertions=false' \
    --features dev-tls --test dev_tls pinned_server_backup_restores_on_a_new_phone -- --ignored --exact
