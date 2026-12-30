#!/usr/bin/env bash
# Runs ON the server (deploy.sh copies and calls it, after building the images). Idempotent:
# secrets and keys are made once and kept; the internal leaf certificates, the configs and the
# routes are rewritten every run.
#   setup.sh <domain> <public-ipv4>
# Layout:
#   /opt/songbird/secrets       root:65532 0750; keys 0640 (services run as 65532); env files 0600
#   /opt/songbird/secrets/link  the internal mTLS leaves (api, delivery, worker) and the CA root
#   /opt/songbird/push-secrets push providers' credentials, mounted into push alone
#   /opt/songbird/billing-secrets  the stores' credentials and Apple's root, mounted into billing alone
#   /opt/songbird/ca            the stack's internal CA (root and intermediate), root only
#   /opt/songbird/offline       private keys no service holds (moderation, support), root only
#   /opt/songbird/config        service configs (no secrets: they reference /run/songbird or env)
#   /opt/songbird/tls           ws/, turn/ and content/ certificates exported from Traefik (certs.py)
set -euo pipefail
domain=${1:?domain}; ip=${2:?public ipv4}
base=/opt/songbird
sec=$base/secrets; cfg=$base/config; push_sec=$base/push-secrets; bill_sec=$base/billing-secrets
install -d -m 0755 "$base" "$cfg" "$base/tls"
install -d -m 0750 -o root -g 65532 "$sec" "$sec/link" "$push_sec" "$bill_sec"
install -d -m 0700 "$base/ca" "$base/offline"
install -d -m 0700 -o 65532 -g 65532 "$base/admin" "$base/mailbox-keys"

own() { chown root:65532 "$1"; chmod 0640 "$1"; }
hexfile() { # a 32-byte hex key, made once
  local f="$sec/$1.hex"
  [ -s "$f" ] || { (umask 077; openssl rand -hex 32 > "$f"); }
  own "$f"
}
for k in push-index jobs registration usernames keys calls livekit-secret profiles storage media \
         requests idempotency cluster franking mailbox-master vault kt kt-log kt-vrf tokens \
         system-key billing; do
  hexfile "$k"
done

if [ ! -s "$sec/env" ]; then
  (umask 077; cat > "$sec/env" <<EOF
SURREAL_USER=root
SURREAL_PASS=$(openssl rand -hex 24)
VALKEY_HOT_PASSWORD=$(openssl rand -hex 24)
VALKEY_JOBS_PASSWORD=$(openssl rand -hex 24)
RUSTFS_ACCESS_KEY=$(openssl rand -hex 12)
RUSTFS_SECRET_KEY=$(openssl rand -hex 24)
EOF
  )
fi
grep -q '^IGGY_ROOT_PASSWORD=' "$sec/env" || echo "IGGY_ROOT_PASSWORD=$(openssl rand -hex 24)" >> "$sec/env"
iggy_pass=$(sed -n 's/^IGGY_ROOT_PASSWORD=//p' "$sec/env")
(umask 077; printf 'IGGY_ROOT_USERNAME=iggy\nIGGY_ROOT_PASSWORD=%s\n' "$iggy_pass" > "$sec/iggy.env")
(umask 077; printf 'LIVEKIT_KEYS=songbird: %s\n' "$(cat "$sec/livekit-secret.hex")" > "$sec/livekit.env")

# Keys whose public half goes into a config: made once by songbird-admin, which prints it.
admin() { docker run --rm --user 0:0 -v "$sec:/sec" -v "$base/offline:/offline" -v "$base/ca:/ca" songbird-admin:dev "$@"; }
if [ ! -s "$sec/push-key.hex" ]; then # X25519: push opens what the api's public half seals
  admin reports keygen --out /sec/push-key.hex | tr -d '\r\n' > "$sec/push-public.hex"
fi
own "$sec/push-key.hex"; chmod 0644 "$sec/push-public.hex"
[ -s "$base/offline/moderation.public" ] \
  || admin reports keygen --out /offline/moderation.key | tr -d '\r\n' > "$base/offline/moderation.public"
[ -s "$base/offline/support.public" ] \
  || admin support keygen --out /offline/support.key | tr -d '\r\n' > "$base/offline/support.public"
# Web Push (UnifiedPush on Android): a VAPID key, no account behind it.
[ -s "$push_sec/vapid.pem" ] || openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$push_sec/vapid.pem" 2>/dev/null
own "$push_sec/vapid.pem"
for f in apns.p8 fcm.json; do [ ! -e "$push_sec/$f" ] || own "$push_sec/$f"; done
# Apple Root CA - G3: the root every App Store transaction chains to, sandbox and
# production alike. Shipped with this directory and checked against the hash billing pins.
here=$(cd "$(dirname "$0")" && pwd)
echo "63343abfb89a6a03ebb57e9b3f5fa7be7c4f5c756f3017b3a8c488c3653e9179  $here/apple-root-ca-g3.cer" \
  | sha256sum -c --quiet - || { echo "apple-root-ca-g3.cer is not Apple Root CA - G3" >&2; exit 1; }
install -m 0640 -o root -g 65532 "$here/apple-root-ca-g3.cer" "$bill_sec/apple-root-ca-g3.cer"
[ ! -e "$bill_sec/apple-iap.p8" ] || own "$bill_sec/apple-iap.p8"
# GIF search, once deploy.sh was given the GIPHY key; absent, the GIF endpoints 503.
gifs=""
if [ -s "$sec/giphy-key" ]; then
  own "$sec/giphy-key"
  gifs='[api.media.gifs]
api_key = { file = "/run/songbird/giphy-key" }'
fi
# The deployment's own abuse limits, once deploy.sh was given them; absent, the public defaults.
abuse=""
if [ -s "$sec/abuse.toml" ]; then
  abuse="[api.abuse]
$(cat "$sec/abuse.toml")"
fi

# The stack's internal CA, once; leaves (at most 90 days) re-issued every run, so a redeploy renews them.
if [ ! -s "$base/ca/int/intermediate.key" ]; then
  rm -rf "$base/ca/root" "$base/ca/int"
  admin ca init-root --out /ca/root --env dev --days 3650 >/dev/null
  admin ca init-intermediate --root /ca/root --out /ca/int --env dev --days 3650 >/dev/null
fi
for n in api delivery worker; do
  rm -f "$sec/link/$n.vps.songbird.internal.crt" "$sec/link/$n.vps.songbird.internal.key"
  admin ca issue --ca /ca/int --name "$n.vps.songbird.internal" --san "$n.vps.songbird.internal" \
    --out /sec/link --days 90 >/dev/null
done
for f in "$sec"/link/*; do own "$f"; done

surreal() { cat <<EOF
addr = "surrealdb:8000"
host = "surrealdb"
user = "root"
pass = { env = "SURREAL_PASS" }
timeout_ms = 30000
EOF
}
hot='addr = "valkey-hot:6379"
pass = { env = "VALKEY_HOT_PASSWORD" }'
jobs_valkey='addr = "valkey-jobs:6379"
pass = { env = "VALKEY_JOBS_PASSWORD" }'
s3='addr = "rustfs:9000"
bucket = "songbird-attachments"
access_key = { env = "RUSTFS_ACCESS_KEY" }
secret_key = { env = "RUSTFS_SECRET_KEY" }'
link() { cat <<EOF
cert_chain = "/run/songbird/link/$1.vps.songbird.internal.crt"
key = { file = "/run/songbird/link/$1.vps.songbird.internal.key" }
ca = "/run/songbird/link/ca.crt"
EOF
}
common() { cat <<EOF
[common]
environment = "dev"
admin_listen = "0.0.0.0:$1"
shutdown_grace_secs = 10
[common.log]
format = "json"
filter = "info"
EOF
}
livekit_settings="secret = { file = \"/run/songbird/calls.hex\" }
livekit_url = \"wss://livekit.$domain\"
api_url = \"http://songbird-livekit:7880\"
api_key = \"songbird\"
api_secret = { file = \"/run/songbird/livekit-secret.hex\" }"
# The mailbox's partitions are fixed when delivery first makes the topic.
mailbox='stream = "songbird"
topic = "mailbox"
partitions = 4
idempotency_secret = { file = "/run/songbird/idempotency.hex" }'

{ common 9102; cat <<EOF

[api]
listen = "0.0.0.0:8443"
server_name = "api.$domain"
push_public_key = "$(cat "$sec/push-public.hex")"
push_index_secret = { file = "/run/songbird/push-index.hex" }
[api.surrealdb]
$(surreal)
[api.valkey_hot]
$hot
[api.jobs]
secret = { file = "/run/songbird/jobs.hex" }
[api.jobs.valkey]
$jobs_valkey
[api.s3]
$s3
[api.registration]
secret = { file = "/run/songbird/registration.hex" }
invite_only = true
allowance = 5
[api.usernames]
secret = { file = "/run/songbird/usernames.hex" }
[api.keys]
secret = { file = "/run/songbird/keys.hex" }
system_key = { file = "/run/songbird/system-key.hex" }
[api.profiles]
secret = { file = "/run/songbird/profiles.hex" }
# Contacts write sealed; the api franks them with [api.send] franking_key below.
sealed_sender = true
[api.storage]
secret = { file = "/run/songbird/storage.hex" }
[api.media]
secret = { file = "/run/songbird/media.hex" }
[api.media.places]
base_url = "http://photon:2322"
$gifs
[api.requests]
secret = { file = "/run/songbird/requests.hex" }
[api.reports]
moderation_key = "$(cat "$base/offline/moderation.public")"
$abuse
[api.send]
$mailbox
cluster_secret = { file = "/run/songbird/cluster.hex" }
franking_key = { file = "/run/songbird/franking.hex" }
node_name = "api.vps.songbird.internal"
$(link api)
[api.send.valkey]
$hot
[api.calls]
$livekit_settings
[api.vault]
secret = { file = "/run/songbird/vault.hex" }
bucket = "songbird-vault"
[api.kt]
secret = { file = "/run/songbird/kt.hex" }
log_key = { file = "/run/songbird/kt-log.hex" }
vrf_key = { file = "/run/songbird/kt-vrf.hex" }
[api.tokens]
secret = { file = "/run/songbird/tokens.hex" }
[api.support]
key = "$(cat "$base/offline/support.public")"
EOF
} > "$cfg/api.toml"

{ common 9101; cat <<EOF

[delivery]
listen = "0.0.0.0:9201"
server_name = "ws.$domain"
franking_key = { file = "/run/songbird/franking.hex" }
[delivery.tls]
cert_chain = "/etc/songbird/tls/tls.crt"
key = { file = "/etc/songbird/tls/tls.key" }
[delivery.mailbox]
backend = "iggy"
[delivery.mailbox.iggy]
addr = "iggy:8090"
user = "iggy"
pass = { env = "IGGY_ROOT_PASSWORD" }
$mailbox
key_dir = "/var/lib/songbird/mailbox-keys"
master_key = { file = "/run/songbird/mailbox-master.hex" }
[delivery.router]
backend = "valkey"
[delivery.router.valkey]
$hot
cluster_secret = { file = "/run/songbird/cluster.hex" }
[delivery.cluster]
node_name = "delivery.vps.songbird.internal"
link_listen = "0.0.0.0:9211"
link_advertise = "172.30.0.10:9211"
$(link delivery)
senders = ["api."]
[delivery.internal]
listen = "172.30.0.10:9212"
node_name = "delivery.vps.songbird.internal"
$(link delivery)
[delivery.jobs]
secret = { file = "/run/songbird/jobs.hex" }
[delivery.jobs.valkey]
$jobs_valkey
[delivery.requests]
secret = { file = "/run/songbird/requests.hex" }
[delivery.requests.valkey]
$hot
[delivery.registry]
poll_ms = 1000
[delivery.registry.surrealdb]
$(surreal)
EOF
} > "$cfg/delivery.toml"

{ common 9105; cat <<EOF

[calls]
webhook_listen = "0.0.0.0:9106"
[calls.valkey_hot]
$hot
[calls.livekit]
$livekit_settings
EOF
} > "$cfg/calls.toml"

{ common 9104; cat <<EOF

[worker]
push_index_secret = { file = "/run/songbird/push-index.hex" }
requests_secret = { file = "/run/songbird/requests.hex" }
kt_vrf_key = { file = "/run/songbird/kt-vrf.hex" }
vault_bucket = "songbird-vault"
[worker.surrealdb]
$(surreal)
[worker.jobs]
secret = { file = "/run/songbird/jobs.hex" }
[worker.jobs.valkey]
$jobs_valkey
[worker.s3]
$s3
[worker.delivery]
node_name = "worker.vps.songbird.internal"
$(link worker)
nodes = [{ addr = "172.30.0.10:9212", name = "delivery.vps.songbird.internal" }]
EOF
} > "$cfg/worker.toml"

# The api keeps push registrations beside the registry (database songbird_push): push reads them there.
{ common 9103; cat <<EOF

[push]
push_key = { file = "/run/songbird/push-key.hex" }
push_index_secret = { file = "/run/songbird/push-index.hex" }
[push.push_tokens]
$(surreal)
database = "songbird_push"
[push.jobs]
secret = { file = "/run/songbird/jobs.hex" }
[push.jobs.valkey]
$jobs_valkey
[push.webpush]
vapid_subject = "mailto:push@$domain"
vapid_key = { file = "/run/songbird-push/vapid.pem" }
EOF
  # Apple's sandbox (development builds) and Firebase, when deploy.sh was given their files.
  if [ -s "$push_sec/apns.p8" ] && [ -s "$push_sec/apns.env" ]; then
    . "$push_sec/apns.env"
    cat <<EOF
[push.apns]
team_id = "$APNS_TEAM_ID"
key_id = "$APNS_KEY_ID"
bundle_id = "$APNS_BUNDLE_ID"
key = { file = "/run/songbird-push/apns.p8" }
sandbox = ${APNS_SANDBOX:-true}
EOF
  fi
  if [ -s "$push_sec/fcm.json" ]; then
    printf '[push.fcm]\nservice_account = { file = "/run/songbird-push/fcm.json" }\n'
  fi
} > "$cfg/push.toml"

{ common 9107; cat <<EOF

[billing]
listen = "0.0.0.0:8445"
environment = "sandbox"
secret = { file = "/run/songbird/billing.hex" }
[billing.surrealdb]
$(surreal)
database = "billing"
[billing.tokens]
secret = { file = "/run/songbird/tokens.hex" }
EOF
  # The plans the apps sell: the same IDs in App Store Connect and the Play Console.
  for p in plus.monthly:plus plus.yearly:plus family.monthly:family family.yearly:family; do
    printf '[[billing.products]]\nid = "%s"\nplan = "%s"\n' "${p%%:*}" "${p#*:}"
  done
  # Apple's sandbox: TestFlight and development builds buy there, at no cost. Billing
  # checks each signed transaction against Apple's root itself; with an In-App Purchase key it
  # also asks Apple's sandbox API for the subscription's current state (renewals, refunds).
  cat <<EOF
[billing.apple]
bundle_id = "chat.songbird.app"
root_ca = "/run/songbird-billing/apple-root-ca-g3.cer"
EOF
  if [ -s "$bill_sec/apple-iap.p8" ] && [ -s "$bill_sec/apple-iap.env" ]; then
    . "$bill_sec/apple-iap.env"
    cat <<EOF
[billing.apple.api]
issuer_id = "$APPLE_IAP_ISSUER_ID"
key_id = "$APPLE_IAP_KEY_ID"
key = { file = "/run/songbird-billing/apple-iap.p8" }
EOF
  fi
} > "$cfg/billing.toml"

cat > "$cfg/content.toml" <<EOF
mode = "content"
listen = "0.0.0.0:8444"
[tls]
cert = "/etc/songbird/tls/tls.crt"
key = { file = "/etc/songbird/tls/tls.key" }
EOF

cat > "$cfg/livekit.yaml" <<EOF
# Single node, no Valkey (one SFU). As deploy/ansible/roles/calls/templates/livekit.yaml.j2
# otherwise: rooms only as api creates them, TURN relays only to the public internet.
port: 7880
bind_addresses: ["0.0.0.0"]
rtc:
  tcp_port: 7881
  udp_port: 7882
  use_external_ip: false
  node_ip: "$ip"
  congestion_control: { enabled: true, allow_pause: true }
turn:
  enabled: true
  domain: "turn.$domain"
  tls_port: 5349
  udp_port: 3478
  external_tls: false
  cert_file: /tls/turn/tls.crt
  key_file: /tls/turn/tls.key
  deny_peer_cidrs: [0.0.0.0/8, 10.0.0.0/8, 100.64.0.0/10, 127.0.0.0/8, 169.254.0.0/16, 172.16.0.0/12, 192.168.0.0/16, "::1/128", fc00::/7, fe80::/10]
room:
  auto_create: false
  empty_timeout: 180
  departure_timeout: 20
  max_participants: 128
webhook:
  api_key: songbird
  urls: ["http://songbird-calls:9106/livekit"]
logging: { json: true, level: info, pion_level: error }
EOF

# Routes in Coolify's Traefik (file provider, watched). Songbird's routers keep no access log:
# no client IPs from Songbird traffic in Traefik's log (invariant 6).
cat > /data/coolify/proxy/dynamic/songbird.yaml <<EOF
http:
  routers:
    songbird-api:
      rule: Host(\`api.$domain\`)
      entryPoints: [https]
      service: songbird-api
      tls: { certResolver: letsencrypt }
      observability: { accessLogs: false }
    songbird-billing:
      rule: Host(\`billing.$domain\`)
      entryPoints: [https]
      service: songbird-billing
      tls: { certResolver: letsencrypt }
      observability: { accessLogs: false }
    songbird-livekit:
      rule: Host(\`livekit.$domain\`)
      entryPoints: [https]
      service: songbird-livekit
      tls: { certResolver: letsencrypt }
      observability: { accessLogs: false }
    # The bare domain answers only what pack links need: Apple's and Google's
    # association files and the page for a phone without Songbird, all from the api.
    songbird-links:
      rule: >-
        Host(\`$domain\`) && (Path(\`/.well-known/apple-app-site-association\`)
        || Path(\`/.well-known/assetlinks.json\`) || Path(\`/pack\`))
      entryPoints: [https]
      service: songbird-api
      tls: { certResolver: letsencrypt }
      observability: { accessLogs: false }
    # Only so Traefik obtains (and renews) certificates for ws., content. and turn. (its domains
    # list); certs.py exports them. It must not match ws. or content.: an HTTP router for either
    # answers it itself instead of the TCP passthrough below (measured: 418 from noop). turn. is
    # LiveKit's on 5349.
    songbird-certs:
      rule: Host(\`turn.$domain\`)
      entryPoints: [https]
      service: noop@internal
      tls:
        certResolver: letsencrypt
        domains: [{ main: "ws.$domain" }, { main: "turn.$domain" }, { main: "content.$domain" }]
      observability: { accessLogs: false }
    songbird-http:
      rule: Host(\`$domain\`) || Host(\`api.$domain\`) || Host(\`billing.$domain\`) || Host(\`livekit.$domain\`)
      entryPoints: [http]
      middlewares: [songbird-https]
      service: noop@internal
      observability: { accessLogs: false }
  middlewares:
    songbird-https:
      redirectScheme: { scheme: https, permanent: true }
  services:
    songbird-api:
      loadBalancer: { servers: [{ url: "http://songbird-api:8443" }] }
    songbird-billing:
      loadBalancer: { servers: [{ url: "http://songbird-billing:8445" }] }
    songbird-livekit:
      loadBalancer: { servers: [{ url: "http://songbird-livekit:7880" }] }
tcp:
  routers:
    # Delivery terminates TLS itself: the device signs the TLS exporter.
    songbird-ws:
      rule: HostSNI(\`ws.$domain\`)
      entryPoints: [https]
      service: songbird-delivery
      tls: { passthrough: true }
    # The content relay terminates its own TLS too: the app pins nothing but checks the name.
    songbird-content:
      rule: HostSNI(\`content.$domain\`)
      entryPoints: [https]
      service: songbird-content
      tls: { passthrough: true }
  services:
    songbird-delivery:
      loadBalancer: { servers: [{ address: "songbird-delivery:9201" }] }
    songbird-content:
      loadBalancer: { servers: [{ address: "songbird-content:8444" }] }
EOF

install -m 0755 "$(dirname "$0")/certs.py" /usr/local/sbin/songbird-certs
cat > /etc/systemd/system/songbird-certs.service <<EOF
[Unit]
Description=Export Songbird's ws./turn./content. certificates from Coolify's Traefik
[Service]
Type=oneshot
ExecStart=/usr/local/sbin/songbird-certs $domain
EOF
cat > /etc/systemd/system/songbird-certs.timer <<'EOF'
[Unit]
Description=Daily export of Songbird's certificates (Traefik renews 30 days before expiry)
[Timer]
OnCalendar=daily
RandomizedDelaySec=1h
Persistent=true
[Install]
WantedBy=timers.target
EOF
systemctl daemon-reload
systemctl enable --now songbird-certs.timer >/dev/null
echo "setup: secrets, internal certificates, configs, routes and certificate timer in place for $domain"
