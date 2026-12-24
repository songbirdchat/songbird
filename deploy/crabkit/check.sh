#!/usr/bin/env bash
# Run only against a disposable local SFU. No application environment file.
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${CRABKIT_SRC:?Set CRABKIT_SRC to a local github.com/sockudo/crabkit checkout}"
revision=b75b7f75fc0e9545e86650e63beb3f358ce9f959
baseline=docker.io/sockudo/crabkit@sha256:53c70e3c82b43269aeb471e4e4099270777df14f83bfdbdec37c123eac2582da
engine=${CONTAINER_ENGINE:-docker}
case "${1:-}" in
    --baseline) CRABKIT_TEST_IMAGE=$baseline ;;
    "")
        CRABKIT_TEST_IMAGE="localhost/songbird-crabkit:$revision"
        git --no-replace-objects -C "$CRABKIT_SRC" archive "$revision" Dockerfile .cargo Cargo.lock Cargo.toml crates xtask LICENSE |
            "$engine" build --cpuset-cpus=0-1 -t "$CRABKIT_TEST_IMAGE" -
        ;;
    *) echo "usage: $0 [--baseline]" >&2; exit 2 ;;
esac
export CRABKIT_TEST_IMAGE
umask 077
mkdir -p target
CRABKIT_TEST_SECCOMP=$(mktemp "$PWD/target/crabkit-seccomp.XXXXXXXX")
export CRABKIT_TEST_SECCOMP
trap 'rm -f -- "$CRABKIT_TEST_SECCOMP"' EXIT
git --no-replace-objects -C "$CRABKIT_SRC" show "$revision:deploy/seccomp-io-uring.json" > "$CRABKIT_TEST_SECCOMP"
project="songbird-crabkit-$(openssl rand -hex 6)"
CRABKIT_TEST_SECRET=$(openssl rand -hex 32)
export CRABKIT_TEST_SECRET
CRABKIT_TEST_CONFIG=$(cat deploy/crabkit/livekit.yaml)
export CRABKIT_TEST_CONFIG
compose() {
    "$engine" compose --env-file /dev/null -p "$project" -f deploy/crabkit/compose.yaml "$@"
}
# The Podman compatibility API mistakes the profile contents for a file name.
# Use Podman's native CLI so the io_uring profile remains enforced.
if [[ $("$engine" --version) = *podman* ]]; then
    LIVEKIT_CONFIG="$CRABKIT_TEST_CONFIG" LIVEKIT_KEYS="songbirdtest: $CRABKIT_TEST_SECRET" \
    "$engine" run -d --name "$project" --cap-drop=ALL --read-only --memory=512m --pids-limit=64 \
        --log-driver=none --security-opt=no-new-privileges --security-opt="seccomp=$CRABKIT_TEST_SECCOMP" \
        --publish 127.0.0.1::7880 --env LIVEKIT_CONFIG --env LIVEKIT_KEYS \
        "$CRABKIT_TEST_IMAGE" --threads 1 >/dev/null
    trap '"$engine" rm --force "$project" >/dev/null; rm -f -- "$CRABKIT_TEST_SECCOMP"' EXIT
    endpoint=$("$engine" port "$project" 7880/tcp)
else
    trap 'compose down -t 2; rm -f -- "$CRABKIT_TEST_SECCOMP"' EXIT
    compose up --detach
    endpoint=$(compose port crabkit 7880)
fi
[[ $endpoint =~ ^127\.0\.0\.1:([0-9]+)$ ]] || { echo "expected a loopback port" >&2; exit 1; }
export CRABKIT_TEST_PORT=${BASH_REMATCH[1]}
cargo test --locked -p songbird-calls --test crabkit -- --ignored
