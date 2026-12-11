#!/bin/sh
# Runs a headless test peer (examples/test_peer.rs): a real core with an account of its own
# on the development backend. The first run registers it with a fresh invite and names it;
# later runs keep the account.
#
#   apps/desktop/scripts/dev-peer.sh <username> <peer-dir> [name people see]
#
# Commands go to <peer-dir>/commands, one a line (they are listed in test_peer.rs); what the
# peer does is in <peer-dir>/log. SONGBIRD_DEV_ROOT names the checkout whose backend is
# running (it mints the invite and holds endpoint.json and the built peer); it defaults to
# this checkout. Build the peer first:
#   (cd apps/desktop && cargo build --features dev-shots --example test_peer)
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
root=${SONGBIRD_DEV_ROOT:-$(cd "$here/../.." && pwd)}
name=${1:?usage: dev-peer.sh <username> <peer-dir>}
dir=${2:?usage: dev-peer.sh <username> <peer-dir>}
mkdir -p "$dir"
if [ ! -d "$dir/data" ]; then
  PEER_INVITE=$(cd "$root" && SONGBIRD_DEV_DATABASE=${SONGBIRD_DEV_DATABASE:-desktop} scripts/dev-app-backend.sh invite 2>/dev/null | tail -1)
  export PEER_INVITE
fi
[ -z "${3:-}" ] || export PEER_SHOWN="$3"
touch "$dir/commands"
export SONGBIRD_DEV_ENDPOINT="$root/target/dev-tls/endpoint.json" PEER_DIR="$dir" PEER_NAME="$name"
exec "$root/apps/desktop/target/debug/examples/test_peer" >> "$dir/log" 2>&1
