#!/usr/bin/env bash
# Runs the api and delivery services locally for the apps (apps/ios-native, apps/android-native, apps/desktop) to talk to:
# registration with proof of work, usernames, devices, invites and the delivery
# WebSocket, against the docker compose stores. Development only.
#
#   cargo xtask compose up            # the stores (once)
#   scripts/dev-app-backend.sh        # api on http://127.0.0.1:8443, delivery on 127.0.0.1:9201
#   scripts/dev-app-backend.sh --lan  # the same on this Mac's LAN address, over development TLS
#   scripts/dev-app-backend.sh invite # mint an invite code (prints it once)
#
# --lan is for phones on the same network: songbird-admin makes this machine's
# development CA once and a certificate for its LAN address on every start, under target/dev-tls,
# and the api and delivery serve TLS with it on that address. It writes target/dev-tls/endpoint.json
# for development builds of the core (SONGBIRD_DEV_BACKEND=target/dev-tls scripts/build-core.sh),
# which pin that CA to that address alone. The address is en0's, or SONGBIRD_LAN_IP.
# With --lan a content relay (songbird-proxy in content mode) runs beside them, for link
# previews, on SONGBIRD_DEV_CONTENT_PORT (8444).
# Ports: SONGBIRD_DEV_API_PORT (8443), SONGBIRD_DEV_DELIVERY_PORT (9201), and the admin ports
# SONGBIRD_DEV_API_ADMIN_PORT (9102) and SONGBIRD_DEV_DELIVERY_ADMIN_PORT (9101).
# SONGBIRD_DEV_DATABASE names a SurrealDB database of its own, for a second backend beside
# another checkout's (each pins its own secrets in the registry).
#
# Secrets are generated into target/dev-app-backend (git-ignored), never the repository.
set -euo pipefail
cd "$(dirname "$0")/.."

dir=target/dev-app-backend
mkdir -p "$dir"
chmod 700 "$dir"
[ -f .env ] || { echo "run 'cargo xtask compose up' first (it writes .env)" >&2; exit 1; }
set -a; . ./.env; set +a

secret() { # a 64-hex secret file, made once
  local f="$dir/$1.hex"
  [ -f "$f" ] || { (umask 077; openssl rand -hex 32 > "$f"); }
  echo "$PWD/$f"
}

# The push service's key pair, made once. The apps get the public half with the endpoint: they
# seal their push addresses for private groups to it. No push service runs here.
push_public() {
  [ -s "$dir/push-public.hex" ] || {
    rm -f "$dir/push-key.hex"
    cargo run -q -p songbird-admin -- reports keygen --out "$dir/push-key.hex" \
      | tr -d '\r\n' > "$dir/push-public.hex"
  }
  cat "$dir/push-public.hex"
}

# The moderators' key pair for reports, made once (it is offline in a real deployment). Read a
# report with: songbird-admin reports open … --key target/dev-app-backend/moderation-key.hex
moderation_public() {
  [ -s "$dir/moderation-public.hex" ] || {
    rm -f "$dir/moderation-key.hex"
    cargo run -q -p songbird-admin -- reports keygen --out "$dir/moderation-key.hex" \
      | tr -d '\r\n' > "$dir/moderation-public.hex"
  }
  cat "$dir/moderation-public.hex"
}

if [ "${1:-}" = "invite" ]; then
  # Into the backend's own database when SONGBIRD_DEV_DATABASE names one.
  db=${SONGBIRD_DEV_DATABASE:-songbird}
  cargo run -q -p songbird-admin -- invites create --addr 127.0.0.1:47800 --count 1 \
    --database "$db" --confirm "songbird/$db" --audit-log "$PWD/$dir/admin-audit.jsonl"
  exit 0
fi

api_port=${SONGBIRD_DEV_API_PORT:-8443}
delivery_port=${SONGBIRD_DEV_DELIVERY_PORT:-9201}
api_admin=${SONGBIRD_DEV_API_ADMIN_PORT:-9102}
delivery_admin=${SONGBIRD_DEV_DELIVERY_ADMIN_PORT:-9101}
content_port=${SONGBIRD_DEV_CONTENT_PORT:-8444}
database=""
[ -z "${SONGBIRD_DEV_DATABASE:-}" ] || database="database = \"$SONGBIRD_DEV_DATABASE\""
lan=""
if [ "${1:-}" = "--lan" ]; then
  lan=${SONGBIRD_LAN_IP:-$(ipconfig getifaddr en0 2>/dev/null || true)}
  [ -n "$lan" ] || { echo "no LAN address: set SONGBIRD_LAN_IP" >&2; exit 1; }
  tls=target/dev-tls
  cargo run -q -p songbird-admin -- ca dev-lan --out "$tls" --ip "$lan" --ip 127.0.0.1
  host=$lan
  api_tls="[api.tls]
cert_chain = \"$PWD/$tls/lan.crt\"
key = { file = \"$PWD/$tls/lan.key\" }"
  delivery_tls="[delivery.tls]
cert_chain = \"$PWD/$tls/lan.crt\"
key = { file = \"$PWD/$tls/lan.key\" }"
  delivery_name=$lan
  cat > "$dir/content.toml" <<TOML
listen = "$lan:$content_port"
mode = "content"
[tls]
cert = "$PWD/$tls/lan.crt"
key = { file = "$PWD/$tls/lan.key" }
TOML
  ca_hex=$(od -An -v -tx1 "$tls/dev-ca.crt" | tr -d ' \n')
  # A partially restarted backend must never advertise the previous pin.
  rm -f "$tls/token-public.hex"
  push_pub=$(push_public)
  cat > "$tls/endpoint.json" <<JSON
{"api":"https://$lan:$api_port","api_name":"api.localhost","ws_addr":"$lan:$delivery_port","ws_name":"$lan","billing":"https://$lan:$api_port","proxy":null,"content_relay":"$lan:$content_port","push_key":"$push_pub","dev_ca":"$ca_hex"}
JSON
else
  host=127.0.0.1
  api_tls=""
  delivery_tls=""
  delivery_name=localhost
fi

# Calls: compose's LiveKit on loopback. With --lan the phones can't reach that, so a
# LiveKit of its own (songbird-livekit-lan) serves the LAN address and advertises it for media;
# one already running is kept (another checkout's backend may share it).
livekit_url="ws://127.0.0.1:${SB_PORT_LIVEKIT:-47880}"
livekit_api="http://127.0.0.1:${SB_PORT_LIVEKIT:-47880}"
if [ -n "$lan" ]; then
  cat > "$dir/livekit-lan.yaml" <<YAML
# LiveKit for phones on the LAN, development only (deploy/compose/livekit.yaml, on $lan).
port: 7880
bind_addresses: ["0.0.0.0"]
rtc:
  tcp_port: 7881
  udp_port: 7882
  use_external_ip: false
  node_ip: $lan
logging:
  json: true
  level: info
room:
  auto_create: false
  empty_timeout: 180
  departure_timeout: 20
YAML
  if [ "$(docker inspect -f '{{.State.Running}}' songbird-livekit-lan 2>/dev/null)" != true ]; then
    image=$(sed -n 's/^ *image: \(livekit\/livekit-server:.*\)$/\1/p' deploy/compose/compose.yaml)
    docker rm -f songbird-livekit-lan >/dev/null 2>&1 || true
    docker run -d --name songbird-livekit-lan -e LIVEKIT_KEYS="$LIVEKIT_API_KEY: $LIVEKIT_API_SECRET" \
      -v "$PWD/$dir/livekit-lan.yaml:/etc/livekit.yaml:ro" -p "$lan:7880:7880" -p "$lan:7881:7881" \
      -p "$lan:7882:7882/udp" -p 127.0.0.1:17880:7880 "$image" --config /etc/livekit.yaml >/dev/null
  fi
  livekit_url="ws://$lan:7880"
  livekit_api="http://127.0.0.1:17880"
fi

# 1:1 and group calls and PUT /v1/messages go through the API's send path: without it
# they answer 503. So delivery runs as a one-node cluster on compose's Iggy, the deployed shape,
# and the API links to it with a node certificate from a development link CA (made once; the
# leaves are issued on every start). A stream per database, so two backends never share one.
link=$dir/link
link_port=${SONGBIRD_DEV_LINK_PORT:-$((delivery_port + 10))}
stream=dev_${SONGBIRD_DEV_DATABASE:-songbird}
delivery_node=delivery.dev.songbird.internal
api_node=api.dev.songbird.internal
admin() { cargo run -q -p songbird-admin -- "$@" >/dev/null; }
if [ ! -f "$link/ca/intermediate.key" ]; then
  rm -rf "$link"
  admin ca init-root --out "$link/root" --env dev
  # Its own directory: written into the root's, it would truncate root.crt as it copies it.
  admin ca init-intermediate --root "$link/root" --out "$link/ca" --env dev --days 3650
fi
for node in "$delivery_node" "$api_node"; do
  admin ca issue --ca "$link/ca" --name "$node" --san "$node" --out "$link"
done
mkdir -p "$dir/mailbox-keys"
chmod 700 "$dir/mailbox-keys"

# The backup vault keeps its own bucket, which the API doesn't make: without the
# vault and the plan tokens, "Back up to Songbird servers" answers 503.
curl -fsS -o /dev/null -X PUT --aws-sigv4 "aws:amz:us-east-1:s3" \
  --user "$RUSTFS_ACCESS_KEY:$RUSTFS_SECRET_KEY" http://127.0.0.1:47900/songbird-vault 2>/dev/null || true

push_pub=$(push_public)
moderation_pub=$(moderation_public)
cat > "$dir/api.toml" <<TOML
[common]
environment = "dev"
admin_listen = "127.0.0.1:$api_admin"
shutdown_grace_secs = 5
[common.log]
format = "pretty"
filter = "info"

[api]
listen = "$host:$api_port"
server_name = "api.localhost"
push_public_key = "$push_pub"
push_index_secret = { file = "$(secret push-index)" }
[api.surrealdb]
addr = "127.0.0.1:47800"
host = "localhost"
user = "root"
$database
pass = { env = "SURREAL_PASS" }
timeout_ms = 30000  # Podman on macOS forwards ports slowly at first
[api.valkey_hot]
addr = "127.0.0.1:47379"
pass = { env = "VALKEY_HOT_PASSWORD" }
[api.jobs]
secret = { file = "$(secret jobs)" }
[api.jobs.valkey]
addr = "127.0.0.1:47380"
pass = { env = "VALKEY_JOBS_PASSWORD" }
[api.s3]
addr = "127.0.0.1:47900"
bucket = "songbird-attachments"
access_key = { env = "RUSTFS_ACCESS_KEY" }
secret_key = { env = "RUSTFS_SECRET_KEY" }
[api.registration]
secret = { file = "$(secret registration)" }
invite_only = ${SONGBIRD_INVITE_ONLY:-true}
allowance = 5
[api.usernames]
secret = { file = "$(secret usernames)" }
[api.keys]
secret = { file = "$(secret keys)" }
# Profiles (names, access keys for first messages), synced settings and message requests:
# without them the app's first messages are refused.
[api.profiles]
sealed_sender = true
secret = { file = "$(secret profiles)" }
[api.storage]
secret = { file = "$(secret storage)" }
# Attachment downloads (signed media URLs): without it every download answers 503.
[api.media]
secret = { file = "$(secret media)" }
[api.requests]
secret = { file = "$(secret requests)" }
[api.reports]
moderation_key = "$moderation_pub"
[api.send]
franking_key = { file = "$(secret franking)" }
stream = "$stream"
topic = "mailbox"
partitions = 2
idempotency_secret = { file = "$(secret idempotency)" }
cluster_secret = { file = "$(secret cluster)" }
node_name = "$api_node"
cert_chain = "$PWD/$link/$api_node.crt"
key = { file = "$PWD/$link/$api_node.key" }
ca = "$PWD/$link/ca.crt"
[api.send.valkey]
addr = "127.0.0.1:47379"
pass = { env = "VALKEY_HOT_PASSWORD" }
[api.calls]
secret = { file = "$(secret calls)" }
livekit_url = "$livekit_url"
api_url = "$livekit_api"
api_key = "$LIVEKIT_API_KEY"
api_secret = { env = "LIVEKIT_API_SECRET" }
[api.vault]
secret = { file = "$(secret vault)" }
bucket = "songbird-vault"
[api.tokens]
secret = { file = "$(secret tokens)" }
$api_tls
TOML

# Opt in with the same key file as deploy/dev-vps. Only the API reads the key.
if [ -n "${SONGBIRD_GIPHY_KEY:-}" ]; then
  case "$SONGBIRD_GIPHY_KEY" in
    /*) ;;
    *) echo "SONGBIRD_GIPHY_KEY must be an absolute file path" >&2; exit 1 ;;
  esac
  [ -f "$SONGBIRD_GIPHY_KEY" ] && [ -r "$SONGBIRD_GIPHY_KEY" ] && [ -s "$SONGBIRD_GIPHY_KEY" ] || {
    echo "SONGBIRD_GIPHY_KEY must name a readable, nonempty key file" >&2; exit 1
  }
  python3 - "$dir/api.toml" "$SONGBIRD_GIPHY_KEY" <<'PYGIF'
import json, sys
with open(sys.argv[1], "a", encoding="utf-8") as config:
    print("[api.media.gifs]", file=config)
    print("api_key = { file = " + json.dumps(sys.argv[2], ensure_ascii=False) + " }", file=config)
PYGIF
fi

cat > "$dir/delivery.toml" <<TOML
[common]
environment = "dev"
admin_listen = "127.0.0.1:$delivery_admin"
shutdown_grace_secs = 5
[common.log]
format = "pretty"
filter = "info"

[delivery]
listen = "$host:$delivery_port"
server_name = "$delivery_name"
franking_key = { file = "$(secret franking)" }
[delivery.mailbox]
backend = "iggy"
[delivery.mailbox.iggy]
addr = "127.0.0.1:${SB_PORT_IGGY:-47890}"
user = "$IGGY_ROOT_USERNAME"
pass = { env = "IGGY_ROOT_PASSWORD" }
stream = "$stream"
topic = "mailbox"
partitions = 2
idempotency_secret = { file = "$(secret idempotency)" }
key_dir = "$PWD/$dir/mailbox-keys"
master_key = { file = "$(secret mailbox-master)" }
[delivery.router]
backend = "valkey"
[delivery.router.valkey]
addr = "127.0.0.1:47379"
pass = { env = "VALKEY_HOT_PASSWORD" }
cluster_secret = { file = "$(secret cluster)" }
[delivery.cluster]
node_name = "$delivery_node"
link_listen = "127.0.0.1:$link_port"
link_advertise = "127.0.0.1:$link_port"
cert_chain = "$PWD/$link/$delivery_node.crt"
key = { file = "$PWD/$link/$delivery_node.key" }
ca = "$PWD/$link/ca.crt"
senders = ["api."]
[delivery.requests]
secret = { file = "$(secret requests)" }
[delivery.requests.valkey]
addr = "127.0.0.1:47379"
pass = { env = "VALKEY_HOT_PASSWORD" }
[delivery.registry]
poll_ms = 1000
[delivery.registry.surrealdb]
addr = "127.0.0.1:47800"
host = "localhost"
user = "root"
$database
pass = { env = "SURREAL_PASS" }
timeout_ms = 30000  # Podman on macOS forwards ports slowly at first
$delivery_tls
TOML

cargo build -q -p songbird-api -p songbird-delivery ${lan:+-p songbird-proxy}
trap 'kill 0' EXIT
target/debug/songbird-api --config "$dir/api.toml" &
# One after the other: on a new database each defines the schema, which conflicts at once.
until (exec 3<>"/dev/tcp/$host/$api_port") 2>/dev/null; do
  kill -0 $! 2>/dev/null || { echo "the api exited" >&2; exit 1; }
  sleep 0.2
done
target/debug/songbird-delivery --config "$dir/delivery.toml" &
[ -z "$lan" ] || target/debug/songbird-proxy --config "$dir/content.toml" &
if [ -n "$lan" ]; then
  # Optimized phone builds require an explicit backup issuance key. Keep it
  # beside the matching endpoint for offline builds. Publish only after TLS verifies.
  scripts/dev-backup-key.sh "$tls" > "$tls/token-public.hex.new"
  mv "$tls/token-public.hex.new" "$tls/token-public.hex"
  echo "api: https://$lan:$api_port · delivery: $lan:$delivery_port (TLS, server name $lan) · content relay: $lan:$content_port · development CA: target/dev-tls/dev-ca.crt"
  echo "core for the phones: SONGBIRD_DEV_BACKEND=target/dev-tls scripts/build-core.sh ios dev (or android)"
else
  echo "api: http://127.0.0.1:$api_port (server name api.localhost) · delivery: 127.0.0.1:$delivery_port (server name localhost)"
fi
wait
