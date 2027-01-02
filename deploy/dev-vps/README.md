# Test environment on one Coolify server

The whole stack on one server, for trying the apps against every service. Not `beta`: no mTLS to
the stores, no backups, `environment = "dev"`. Production-shaped environments use
`deploy/bin/env-up`.

```bash
deploy/dev-vps/deploy.sh root@<server> <domain> <ipv4>          # build on the server, configure, start
deploy/dev-vps/deploy.sh root@<server> <domain> <ipv4> invite   # one invite code
deploy/dev-vps/deploy.sh root@<server> <domain> <ipv4> status   # containers and each service's /readyz
```

Push to phones needs the providers' credentials, sent only when given (they go to
`/opt/songbird/push-secrets`, mounted into the push service alone):

```bash
SONGBIRD_APNS_KEY=<AuthKey.p8> SONGBIRD_APNS_KEY_ID=<id> SONGBIRD_APNS_TEAM_ID=<team> \
SONGBIRD_FCM_SERVICE_ACCOUNT=<service-account.json> \
  deploy/dev-vps/deploy.sh root@<server> <domain> <ipv4>
```

GIF search needs a GIPHY **API** key (not the SDK one: the SDK would talk to GIPHY from the phones,
and the api proxies every search so GIPHY never learns who searched). Put the key alone
in a file outside the repository and pass it once; it stays in `/opt/songbird/secrets`:

```bash
SONGBIRD_GIPHY_KEY=~/.songbird-secrets/giphy-key \
  deploy/dev-vps/deploy.sh root@<server> <domain> <ipv4>
```

The deployment's own [abuse limits](../../docs/RUNBOOKS/abuse.md) are passed the same way, with
`SONGBIRD_ABUSE_LIMITS=<file>`. Without them the public defaults hold.

Billing takes TestFlight's App Store purchases with no credentials: it checks each signed
transaction against Apple Root CA - G3 (`apple-root-ca-g3.cer` here, its hash checked on the
server). With `SONGBIRD_APPLE_IAP_KEY=<.p8> SONGBIRD_APPLE_IAP_KEY_ID=… SONGBIRD_APPLE_IAP_ISSUER_ID=…`
it also asks Apple's sandbox API for renewals and refunds; the key goes to
`/opt/songbird/billing-secrets`, mounted into billing alone.

Until testers can buy (it needs a company and Apple's Paid Apps Agreement), give everyone Plus
for a while. The apps then say "Plus is free while Songbird is in testing" instead of
offering to buy it. It applies within a minute, with no restart and no new app build; when the
days run out, everyone is back on their own plan by itself:

```bash
deploy/dev-vps/deploy.sh root@<server> <domain> <ipv4> testing-on 90   # days
deploy/dev-vps/deploy.sh root@<server> <domain> <ipv4> testing         # on or off, until when
deploy/dev-vps/deploy.sh root@<server> <domain> <ipv4> testing-off     # asks you to type OFF
```

`SONGBIRD_APNS_SANDBOX=true` (the default) suits development builds from Xcode; TestFlight and
App Store builds need a production key and `false`. Web Push (UnifiedPush) needs nothing: the
VAPID key is made on the server.

Before the first run: A records (DNS only, not proxied) for `api.`, `ws.`, `billing.`, `content.`,
`livekit.` and `turn.` pointing at the server, and inbound TCP 7881, UDP 7882, TCP 5349 and UDP
3478 in its firewall.

| Name | Served by | TLS |
| --- | --- | --- |
| `api.<domain>` | api | Traefik |
| `ws.<domain>:443` | delivery | delivery itself (SNI passthrough: the device signs the TLS exporter) |
| `billing.<domain>` | billing in Apple's sandbox: TestFlight purchases (free) redeem once App Store Connect has the plans (`docs/runbooks/billing.md`) | Traefik |
| `content.<domain>:443` | the link-preview relay (`songbird-proxy`, content mode) | the relay itself (SNI passthrough) |
| `livekit.<domain>` | LiveKit signalling | Traefik |
| `turn.<domain>:5349` | LiveKit TURN | LiveKit |

The certificates for `ws.`, `turn.` and `content.` come from Traefik and are exported by
`certs.py` daily (restarting the service whose certificate changed). No HTTP router may match
`ws.` or `content.`: Traefik would answer them instead of passing them through.

Inside: SurrealDB (registry and development mailbox), valkey-hot, valkey-jobs, RustFS (attachments and the
backup vaults' bucket), LiveKit, and the services api, delivery, calls, worker, push and billing.
api, delivery and worker speak mTLS to each other with leaves from the stack's own CA
(`/opt/songbird/ca`); the leaves last 90 days and every deploy re-issues them. The moderation and
support keys' private halves stay in `/opt/songbird/offline`. Every service's configuration is
checked (`--check-config`) before the running stack is touched, then they start in order: the
stores, api (a new database's schema), delivery, the rest.

Maps and place search (`docs/RUNBOOKS/maps.md`): the tiles are one PMTiles archive in
the attachments bucket, loaded once it's built; search is Photon (profile `places`, private
network only), started by `up` once its index is in `/opt/songbird/photon`:

```bash
deploy/dev-vps/deploy.sh root@<server> <domain> <ipv4> maps /opt/songbird/maps-build/europe.pmtiles
deploy/dev-vps/deploy.sh root@<server> <domain> <ipv4> photon   # ~32 GB download, then starts it
```

The apps reach this server without a special build: in onboarding, Choose a server takes the
domain and derives `api.`, `ws.`, `billing.` and `content.` from it, then an invite code
and a username register the device. Build the apps as `apps/ios-native`, `apps/android-native`
and `apps/desktop` describe.
