#!/usr/bin/env bash
# Deploys the test stack (compose.yaml) to one server running Coolify. From the repository root:
#   deploy/dev-vps/deploy.sh <ssh-target> <domain> <public-ipv4>     # build, configure, start
#   deploy/dev-vps/deploy.sh <ssh-target> <domain> <ip> invite       # mint one invite code
#   deploy/dev-vps/deploy.sh <ssh-target> <domain> <ip> status       # containers and readiness
# Free Plus for testers who can't buy yet (D-0335); takes effect within a minute, no restart:
#   deploy/dev-vps/deploy.sh <ssh-target> <domain> <ip> testing-on [days, default 90]
#   deploy/dev-vps/deploy.sh <ssh-target> <domain> <ip> testing-off  # asks you to type OFF
#   deploy/dev-vps/deploy.sh <ssh-target> <domain> <ip> testing      # on or off, until when
# Images are built on the server from this checkout (no registry). Secrets are made on the server
# and never leave it. Push providers' credentials are the exception, sent only when given:
#   SONGBIRD_APNS_KEY=<.p8> SONGBIRD_APNS_KEY_ID=… SONGBIRD_APNS_TEAM_ID=… [SONGBIRD_APNS_BUNDLE_ID=chat.songbird.app]
#   [SONGBIRD_APNS_SANDBOX=true]   SONGBIRD_FCM_SERVICE_ACCOUNT=<.json>
# and the App Store Server API's In-App Purchase key, for billing alone (optional, D-0321):
#   SONGBIRD_GIPHY_KEY=<file holding the GIPHY API key>
#   SONGBIRD_APPLE_IAP_KEY=<SubscriptionKey_….p8> SONGBIRD_APPLE_IAP_KEY_ID=… SONGBIRD_APPLE_IAP_ISSUER_ID=…
# Maps and places (D-0318), after the first `up`, each once and then about yearly:
#   deploy/dev-vps/deploy.sh <ssh-target> <domain> <ip> maps <archive.pmtiles on the server>
#   deploy/dev-vps/deploy.sh <ssh-target> <domain> <ip> photon   # Europe's search index, ~32 GB down
set -euo pipefail
cd "$(dirname "$0")/../.."
target=${1:?ssh target}; domain=${2:?domain}; ip=${3:?ipv4}; cmd=${4:-up}
remote=/opt/songbird
r() { ssh -o BatchMode=yes "$target" "$@"; }
compose="docker compose -f $remote/deploy/compose.yaml --project-directory $remote/deploy"
# Waits for a service's /readyz on its admin port, reached at the container's address on the
# stack's network (the images have no shell to check from inside).
ready="ready() { local ip; for _ in \$(seq 1 90); do
    ip=\$(docker inspect -f '{{with index .NetworkSettings.Networks \"songbird_songbird\"}}{{.IPAddress}}{{end}}' \"songbird-\$1\" 2>/dev/null || true)
    if [ -n \"\$ip\" ] && curl -fsS -o /dev/null \"http://\$ip:\$2/readyz\"; then echo \"  \$1 ready\"; return 0; fi
    sleep 2; done; echo \"  \$1 not ready: docker logs songbird-\$1\" >&2; docker logs --tail 30 \"songbird-\$1\" >&2; return 1; }"

case "$cmd" in
invite)
  # Coolify's image cleanup removes images no container uses, as the one-off admin's is.
  r "docker image inspect songbird-admin:dev >/dev/null 2>&1 || (cd $remote/src && DOCKER_BUILDKIT=1 \
     docker build -q -f deploy/docker/Dockerfile --build-arg BIN=songbird-admin -t songbird-admin:dev . >/dev/null)"
  r "set -a; . $remote/secrets/env; set +a; $compose run --rm -e SURREAL_PASS admin \
     invites create --addr surrealdb:8000 --host surrealdb --count 1 \
     --confirm songbird/songbird --audit-log /var/lib/songbird-admin/audit.jsonl"
  exit 0 ;;
testing|testing-on|testing-off)
  case "$cmd" in
  testing) args="show" ;;
  testing-on)
    days=${5:-90}
    [[ "$days" =~ ^[0-9]+$ ]] && (( days >= 1 && days <= 800 )) || { echo "days: 1 to 800" >&2; exit 2; }
    args="on --days $days --confirm songbird/songbird --audit-log /var/lib/songbird-admin/audit.jsonl" ;;
  testing-off)
    echo "Every account goes back to its own plan: testers on Free keep what they have but can't"
    echo "add past Free's limits, and the apps offer Plus for sale again."
    read -r -p "Type OFF to confirm: " answer
    [ "$answer" = OFF ] || { echo "Nothing changed." >&2; exit 1; }
    args="off --confirm songbird/songbird --audit-log /var/lib/songbird-admin/audit.jsonl" ;;
  esac
  r "docker image inspect songbird-admin:dev >/dev/null 2>&1 || (cd $remote/src && DOCKER_BUILDKIT=1 \
     docker build -q -f deploy/docker/Dockerfile --build-arg BIN=songbird-admin -t songbird-admin:dev . >/dev/null)"
  r "set -a; . $remote/secrets/env; set +a; $compose run --rm -e SURREAL_PASS admin \
     plans testing $args --addr surrealdb:8000 --host surrealdb"
  exit 0 ;;
status)
  r "$compose --profile places ps --format 'table {{.Name}}\t{{.Status}}'"
  r "$ready; ready api 9102; ready delivery 9101; ready calls 9105; ready worker 9104; ready push 9103; ready billing 9107"
  exit 0 ;;
maps)
  # Loads a PMTiles archive (built as docs/RUNBOOKS/maps.md says) into RustFS as one object;
  # the api serves it within ten minutes, no restart.
  archive=${5:?the .pmtiles archive, a path on the server}
  r "cd $remote/src && DOCKER_BUILDKIT=1 docker build -q -f deploy/docker/Dockerfile \
     --build-arg BIN=songbird-maps-import -t songbird-maps-import:dev ." >/dev/null
  r "set -a; . $remote/secrets/env; set +a
     docker run --rm --network songbird_songbird --user 65532:65532 \
       -e SONGBIRD_S3_ACCESS_KEY=\"\$RUSTFS_ACCESS_KEY\" -e SONGBIRD_S3_SECRET_KEY=\"\$RUSTFS_SECRET_KEY\" \
       -v \"$archive\":/tiles.pmtiles:ro songbird-maps-import:dev \
       --pmtiles /tiles.pmtiles --s3 rustfs:9000 --bucket songbird-attachments"
  exit 0 ;;
photon)
  # GraphHopper's Photon 1.x database for Europe (OpenStreetMap, ODbL), streamed and unpacked
  # (no archive kept on disk), checked against its published MD5 by a second read of the
  # stream; then the service starts.
  r "cd $remote/deploy && docker build -q -t songbird-photon:dev photon" >/dev/null
  r "set -eu
     url=https://download1.graphhopper.com/public/europe/photon-db-europe-1.0-latest.tar.bz2
     want=\$(curl -fsSL \$url.md5 | cut -d' ' -f1)
     rm -rf $remote/photon.new && install -d -m 0755 $remote/photon.new
     curl -fsSL --retry 5 \$url | tee >(md5sum | cut -d' ' -f1 > $remote/photon.new.md5) \
       | bzip2 -dc | tar -x -C $remote/photon.new
     for _ in \$(seq 1 120); do [ -s $remote/photon.new.md5 ] && break; sleep 1; done
     got=\$(cat $remote/photon.new.md5); rm -f $remote/photon.new.md5
     [ \"\$got\" = \"\$want\" ] || { echo \"photon: MD5 \$got, want \$want\" >&2; rm -rf $remote/photon.new; exit 1; }
     [ -d $remote/photon.new/photon_data ] || { echo 'photon: no photon_data in the archive' >&2; exit 1; }
     chown -R 65532:65532 $remote/photon.new
     $compose --profile places stop photon 2>/dev/null || true
     rm -rf $remote/photon && mv $remote/photon.new $remote/photon
     echo '  photon index loaded'"
  r "$compose --profile places up -d --wait photon"
  exit 0 ;;
up) ;;
*) echo "unknown command $cmd" >&2; exit 1 ;;
esac

echo "== source"
r "install -d -m 0755 $remote/src $remote/deploy"
# Only what the server workspace builds from (apps/ is its own workspace; .claude holds agent state).
rsync -az --delete --exclude target --exclude .git --exclude '.env*' --exclude /.claude \
  --exclude /apps --exclude 'fuzz/corpus' --exclude 'fuzz/artifacts' --exclude '*.key' --exclude '*.pem' \
  ./ "$target:$remote/src/"
rsync -az deploy/dev-vps/ deploy/compose/iggy-seccomp.json "$target:$remote/deploy/"

echo "== images (built on the server)"
r "cd $remote/deploy && docker build -q -t songbird-photon:dev photon" >/dev/null
echo "  songbird-photon:dev"
for bin in songbird-api songbird-delivery songbird-calls songbird-worker songbird-push \
           songbird-billing songbird-proxy songbird-admin; do
  r "cd $remote/src && DOCKER_BUILDKIT=1 docker build -q -f deploy/docker/Dockerfile \
     --build-arg BIN=$bin -t ${bin}:dev ." >/dev/null
  echo "  $bin:dev"
done

if [ -n "${SONGBIRD_APNS_KEY:-}${SONGBIRD_FCM_SERVICE_ACCOUNT:-}" ]; then
  echo "== push providers' credentials"
  r "install -d -m 0750 -o root -g 65532 $remote/push-secrets"
  if [ -n "${SONGBIRD_APNS_KEY:-}" ]; then
    : "${SONGBIRD_APNS_KEY_ID:?with SONGBIRD_APNS_KEY}" "${SONGBIRD_APNS_TEAM_ID:?with SONGBIRD_APNS_KEY}"
    r "umask 077; cat > $remote/push-secrets/apns.p8" < "$SONGBIRD_APNS_KEY"
    printf 'APNS_TEAM_ID=%s\nAPNS_KEY_ID=%s\nAPNS_BUNDLE_ID=%s\nAPNS_SANDBOX=%s\n' \
      "$SONGBIRD_APNS_TEAM_ID" "$SONGBIRD_APNS_KEY_ID" "${SONGBIRD_APNS_BUNDLE_ID:-chat.songbird.app}" \
      "${SONGBIRD_APNS_SANDBOX:-true}" | r "umask 077; cat > $remote/push-secrets/apns.env"
    echo "  APNs key ${SONGBIRD_APNS_KEY_ID} (sandbox ${SONGBIRD_APNS_SANDBOX:-true})"
  fi
  if [ -n "${SONGBIRD_FCM_SERVICE_ACCOUNT:-}" ]; then
    r "umask 077; cat > $remote/push-secrets/fcm.json" < "$SONGBIRD_FCM_SERVICE_ACCOUNT"
    echo "  FCM service account"
  fi
fi

# GIF search (D-0082): the GIPHY API key (an "API" key, not "SDK"), in a file, into the api's
# secrets. Without it the api answers 503 and the apps hide the GIF tab.
if [ -n "${SONGBIRD_GIPHY_KEY:-}" ]; then
  tr -d ' \r\n' < "$SONGBIRD_GIPHY_KEY" | r "umask 077; cat > $remote/secrets/giphy-key"
  echo "  GIPHY key"
fi
if [ -n "${SONGBIRD_APPLE_IAP_KEY:-}" ]; then
  echo "== the App Store Server API key (billing)"
  : "${SONGBIRD_APPLE_IAP_KEY_ID:?with SONGBIRD_APPLE_IAP_KEY}" "${SONGBIRD_APPLE_IAP_ISSUER_ID:?with SONGBIRD_APPLE_IAP_KEY}"
  r "install -d -m 0750 -o root -g 65532 $remote/billing-secrets"
  r "umask 077; cat > $remote/billing-secrets/apple-iap.p8" < "$SONGBIRD_APPLE_IAP_KEY"
  printf 'APPLE_IAP_ISSUER_ID=%s\nAPPLE_IAP_KEY_ID=%s\n' "$SONGBIRD_APPLE_IAP_ISSUER_ID" \
    "$SONGBIRD_APPLE_IAP_KEY_ID" | r "umask 077; cat > $remote/billing-secrets/apple-iap.env"
  echo "  In-App Purchase key ${SONGBIRD_APPLE_IAP_KEY_ID}"
fi

echo "== configuration, keys, internal certificates and routes"
r "bash $remote/deploy/setup.sh $domain $ip"

echo "== certificates for ws., turn. and content.$domain (Traefik, HTTP-01)"
for _ in $(seq 1 40); do
  if r "/usr/local/sbin/songbird-certs $domain"; then break; fi
  sleep 6
done
r "test -s $remote/tls/ws/tls.crt && test -s $remote/tls/turn/tls.crt && test -s $remote/tls/content/tls.crt" \
  || { echo "certificates not issued: check DNS and Traefik's log" >&2; exit 1; }

echo "== configurations checked before anything running is touched"
for s in api delivery calls worker push billing; do
  r "docker run --rm --user 65532:65532 --env-file $remote/secrets/env \
     -v $remote/config/$s.toml:/etc/songbird/config.toml:ro -v $remote/secrets:/run/songbird:ro \
     -v $remote/push-secrets:/run/songbird-push:ro -v $remote/billing-secrets:/run/songbird-billing:ro \
     -v $remote/tls/ws:/etc/songbird/tls:ro \
     songbird-$s:dev --config /etc/songbird/config.toml --check-config" >/dev/null \
    || { echo "  $s: configuration refused (above)" >&2; exit 1; }
  echo "  $s ok"
done
r "docker run --rm --user 65532:65532 -v $remote/config/content.toml:/etc/songbird/config.toml:ro \
   -v $remote/tls/content:/etc/songbird/tls:ro songbird-proxy:dev --config /etc/songbird/config.toml --check-config" >/dev/null
echo "  content ok"

echo "== start"
# The stack's network has a fixed subnet (delivery's address is in its config): an older network
# without one is replaced, which needs the containers down first. Volumes stay.
if [ "$(r "docker network inspect songbird_songbird -f '{{range .IPAM.Config}}{{.Subnet}}{{end}}' 2>/dev/null || true")" != "172.30.0.0/24" ]; then
  r "$compose down --remove-orphans"
fi
r "$compose up -d --wait surrealdb iggy valkey-hot valkey-jobs rustfs"
# The backup vaults' bucket: nothing in the services makes it (the api makes the attachments').
r "set -a; . $remote/secrets/env; set +a
   ip=\$(docker inspect -f '{{with index .NetworkSettings.Networks \"songbird_songbird\"}}{{.IPAddress}}{{end}}' songbird-rustfs-1)
   code=\$(curl -s -o /dev/null -w '%{http_code}' --aws-sigv4 'aws:amz:us-east-1:s3' \
     --user \"\$RUSTFS_ACCESS_KEY:\$RUSTFS_SECRET_KEY\" -X PUT \"http://\$ip:9000/songbird-vault\")
   case \$code in 200|409) echo '  songbird-vault bucket' ;; *) echo \"  songbird-vault: HTTP \$code\" >&2; exit 1 ;; esac"
# One after the other: on a new database each defines the schema, which conflicts at once.
r "$compose up -d --force-recreate api && $ready && ready api 9102"
r "$compose up -d --force-recreate delivery && $ready && ready delivery 9101"
r "$compose up -d --force-recreate --remove-orphans calls worker push billing content livekit \
   && $ready && ready calls 9105 && ready worker 9104 && ready push 9103 && ready billing 9107"
# Place search runs once its index is loaded (the `photon` command).
r "[ -d $remote/photon ] && $compose --profile places up -d --wait photon || echo '  photon: no index yet'"
r "$compose ps --format 'table {{.Name}}\t{{.Status}}'"
