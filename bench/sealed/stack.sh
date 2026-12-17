#!/usr/bin/env bash
# The sealed-send bench's server side (D-0330, D-0332): the real api and delivery binaries, with
# TLS from songbird-admin's CA, sealed sender on, api's send path linked to delivery as in
# deployments, both on the registry in SurrealDB, against the docker compose stores.
#
#   bench/sealed/stack.sh <work dir> start|stop
#
# Ports: api 127.0.0.1:9443 (admin 9192), delivery 127.0.0.1:9292 (admin 9191, node link 9293).
# Registry: namespace `bench`, database `sealed` (what `songbird-loadgen sealed-seed` writes).
# Every load comes from one address here, so the per-IP-range sealed budget is raised; the
# per-recipient-account budget keeps its default (D-0054). API_MAX_CONNECTIONS overrides the
# api's connection cap (its default otherwise); API_LISTEN its address (`[::]:9443` lets
# `--endpoints` reach it from several of this machine's addresses).
set -euo pipefail
cd "$(dirname "$0")/../.."
W=$(mkdir -p "$1" && cd "$1" && pwd); ACTION=${2:-start}
B=target/release
API=api.bench.songbird.internal; DEL=delivery.bench.songbird.internal
stop() {
  for s in api delivery; do
    [ -f "$W/$s.pid" ] && kill "$(cat "$W/$s.pid")" 2>/dev/null || true
    rm -f "$W/$s.pid"
  done
}
if [ "$ACTION" = stop ]; then stop; exit 0; fi
stop

[ -f .env ] || cargo xtask dev-env >/dev/null
set -a; . ./.env; set +a
umask 077
mkdir -p "$W/sec" "$W/keys"
for k in push-index jobs profiles idempotency cluster franking mailbox-master; do
  [ -s "$W/sec/$k.hex" ] || openssl rand -hex 32 > "$W/sec/$k.hex"
done
[ -s "$W/sec/push-public.hex" ] \
  || "$B/songbird-admin" reports keygen --out "$W/sec/push-key.hex" | tr -d '\r\n' > "$W/sec/push-public.hex"

if [ ! -f "$W/pki/leaf/ca.crt" ]; then
  "$B/songbird-admin" ca init-root --out "$W/pki/root" --env bench >/dev/null
  "$B/songbird-admin" ca init-intermediate --root "$W/pki/root" --out "$W/pki/ca" --env bench >/dev/null
  for n in "$API" "$DEL"; do
    "$B/songbird-admin" ca issue --ca "$W/pki/ca" --name "$n" --san "$n" --san 127.0.0.1 \
      --out "$W/pki/leaf" >/dev/null
  done
fi

surreal="addr = \"127.0.0.1:47800\"
host = \"localhost\"
user = \"root\"
pass = { env = \"SURREAL_PASS\" }
namespace = \"bench\"
database = \"sealed\""
hot="addr = \"127.0.0.1:47379\"
pass = { env = \"VALKEY_HOT_PASSWORD\" }"
jobs="addr = \"127.0.0.1:47380\"
pass = { env = \"VALKEY_JOBS_PASSWORD\" }"
mailbox="stream = \"sealedbench\"
topic = \"mailbox\"
partitions = 8
idempotency_secret = { file = \"$W/sec/idempotency.hex\" }"
link() { printf 'cert_chain = "%s"\nkey = { file = "%s" }\nca = "%s"\n' \
  "$W/pki/leaf/$1.crt" "$W/pki/leaf/$1.key" "$W/pki/leaf/ca.crt"; }

cat > "$W/delivery.toml" <<CONF
[common]
environment = "dev"
admin_listen = "127.0.0.1:9191"
shutdown_grace_secs = 5
[common.log]
format = "json"
filter = "warn"
[delivery]
listen = "127.0.0.1:9292"
server_name = "$DEL"
franking_key = { file = "$W/sec/franking.hex" }
[delivery.tls]
cert_chain = "$W/pki/leaf/$DEL.crt"
key = { file = "$W/pki/leaf/$DEL.key" }
[delivery.runtime]
workers = ${DELIVERY_WORKERS:-4}
pin = false
storage_threads = 4
[delivery.mailbox]
backend = "iggy"
max_per_device = 100000
[delivery.mailbox.iggy]
addr = "127.0.0.1:47890"
user = "$IGGY_ROOT_USERNAME"
pass = { env = "IGGY_ROOT_PASSWORD" }
$mailbox
key_dir = "$W/mailbox-keys"
master_key = { file = "$W/sec/mailbox-master.hex" }
[delivery.router]
backend = "valkey"
[delivery.router.valkey]
$hot
cluster_secret = { file = "$W/sec/cluster.hex" }
[delivery.cluster]
node_name = "$DEL"
link_listen = "127.0.0.1:9293"
link_advertise = "127.0.0.1:9293"
$(link "$DEL")
senders = ["api."]
[delivery.jobs]
secret = { file = "$W/sec/jobs.hex" }
[delivery.jobs.valkey]
$jobs
[delivery.registry]
poll_ms = 1000
[delivery.registry.surrealdb]
$surreal
CONF

cat > "$W/api.toml" <<CONF
[common]
environment = "dev"
admin_listen = "127.0.0.1:9192"
shutdown_grace_secs = 5
[common.log]
format = "json"
filter = "warn"
[api]
listen = "${API_LISTEN:-127.0.0.1:9443}"
server_name = "$API"
${API_MAX_CONNECTIONS:+max_connections = $API_MAX_CONNECTIONS}
push_public_key = "$(cat "$W/sec/push-public.hex")"
push_index_secret = { file = "$W/sec/push-index.hex" }
[api.tls]
cert_chain = "$W/pki/leaf/$API.crt"
key = { file = "$W/pki/leaf/$API.key" }
[api.surrealdb]
$surreal
[api.valkey_hot]
$hot
[api.jobs]
secret = { file = "$W/sec/jobs.hex" }
[api.jobs.valkey]
$jobs
[api.s3]
addr = "127.0.0.1:47900"
bucket = "songbird-attachments"
access_key = { env = "RUSTFS_ACCESS_KEY" }
secret_key = { env = "RUSTFS_SECRET_KEY" }
[api.profiles]
secret = { file = "$W/sec/profiles.hex" }
sealed_sender = true
sealed_per_hour = 3600000
sealed_burst = 100000
presence_per_hour = 3600000
presence_burst = 100000
[api.send]
$mailbox
cluster_secret = { file = "$W/sec/cluster.hex" }
franking_key = { file = "$W/sec/franking.hex" }
node_name = "$API"
$(link "$API")
[api.send.valkey]
$hot
CONF

mkdir -p "$W/mailbox-keys"
"$B/songbird-delivery" --config "$W/delivery.toml" >> "$W/delivery.log" 2>&1 &
echo $! > "$W/delivery.pid"
for _ in $(seq 1 300); do curl -sf http://127.0.0.1:9191/readyz >/dev/null && break; sleep 0.1; done
curl -sf http://127.0.0.1:9191/readyz >/dev/null || { echo "delivery not ready"; tail -5 "$W/delivery.log"; exit 1; }
"$B/songbird-api" --config "$W/api.toml" >> "$W/api.log" 2>&1 &
echo $! > "$W/api.pid"
for _ in $(seq 1 300); do curl -sf http://127.0.0.1:9192/readyz >/dev/null && break; sleep 0.1; done
curl -sf http://127.0.0.1:9192/readyz >/dev/null || { echo "api not ready"; tail -5 "$W/api.log"; exit 1; }
echo "api pid $(cat "$W/api.pid"), delivery pid $(cat "$W/delivery.pid")"
