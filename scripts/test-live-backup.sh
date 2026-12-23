#!/usr/bin/env bash
# Requires authorization for api.songbird.chat and ws.songbird.chat. Creates
# and deletes two disposable accounts. No existing app profile is accepted.
# Files must have mode 0600. Invitations are two lines in canonical form.
# Optional QA-only Android token. Observe the AVD independently during the
# 25-second window. A queued message alone does not establish push receipt.
set +x
set -euo pipefail
umask 077
ulimit -c 0
if [[ $# != 2 && $# != 4 ]] || [[ $1 != --production ]] || [[ $# == 4 && $3 != --qa-fcm ]]; then
    echo 'Usage: scripts/test-live-backup.sh --production INVITATIONS [--qa-fcm DISPOSABLE_AVD_TOKEN_FILE]' >&2
    exit 2
fi
root=$(cd "$(dirname "$0")/.." && pwd)
private_file_path() {
    [[ -f $1 && ! -L $1 && -O $1 ]] || { echo 'Expected an owned regular file' >&2; return 2; }
    printf '%s/%s\n' "$(cd "$(dirname "$1")" && pwd)" "$(basename "$1")"
}
invites=$(private_file_path "$2")
unset SONGBIRD_LIVE_FCM_FILE SONGBIRD_LIVE_FCM SONGBIRD_LIVE_BACKUP SONGBIRD_LIVE_INVITES
unset SONGBIRD_DEV_ENDPOINT SONGBIRD_DEV_TOKEN_KEY SONGBIRD_DEV_BACKEND RUST_LOG RUST_BACKTRACE
if [[ $# == 4 ]]; then
    token=$(private_file_path "$4")
fi
cd "$root"
python3 scripts/check-testflight-kt.py
# No network downloads at test time. Pre-cache the pinned libwebrtc and
# dependencies using the same build steps as the core CI job.
work="$root/target/qa/backup-live"
mkdir -p "$work"
export SONGBIRD_LIVE_STATE="$work/recovery"
if [[ -e $SONGBIRD_LIVE_STATE || -L $SONGBIRD_LIVE_STATE ]]; then
    echo 'Previous recovery directory exists. Resolve that cleanup before another run.' >&2
    exit 2
fi
if [[ ! -d ${LK_CUSTOM_WEBRTC:-} ]]; then
    echo 'Load the verified libwebrtc build with scripts/fetch-libwebrtc.sh first.' >&2
    exit 2
fi
cd crates/songbird-ffi
args=(--offline --locked --features testflight --test live_backup --config profile.test.debug-assertions=false)
cargo test "${args[@]}" --no-run
export SONGBIRD_LIVE_INVITES="$invites"
if [[ $# == 4 ]]; then
    export SONGBIRD_LIVE_FCM=disposable-avd SONGBIRD_LIVE_FCM_FILE="$token"
fi
export SONGBIRD_LIVE_BACKUP=api.songbird.chat+ws.songbird.chat
exec cargo test "${args[@]}" -- live_backup --exact --ignored --nocapture --test-threads=1
