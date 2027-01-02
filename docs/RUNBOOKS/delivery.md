# Delivery service degraded modes

Use the private `/metrics` endpoint and the `songbird_delivery_` prefix.
Correlate aggregate counters with readiness and the [WebSocket close
code](../PROTOCOL.md#24-close-codes-and-reconnecting).

| Observation | First check |
| --- | --- |
| 4101 | Open connections and accept rate against configured limits |
| 4100 | Consumer lag and write timeouts |
| 4104 or send refusal 6 | Mailbox availability and enrollment |
| 4000 or 4102 | Device authentication and handshake timing |
| 4200 | Active deployment or drain |

## Cores and threads (thread-per-core)

- `delivery` runs one worker thread per core (`[delivery.runtime] workers`, 0 = every CPU the
  process may use), each pinned to its own CPU with its own listener on the same port
  (`SO_REUSEPORT`: the kernel spreads connections), plus Compio mailbox and link reactors
  and a service control thread. The old `storage_threads` option is ignored.
- On a single server, confine it so the data services keep their own cores: run it with a
  cgroup cpuset (the container's `cpuset`, systemd `AllowedCPUs=`) or `taskset`; pinning follows the
  allowed CPUs, in order.
  Give `workers` fewer CPUs than allowed so the mailbox threads have room.
- Logs at start: `websocket listeners bound cores=N pinned=true` and `mailbox started executor="compio"`. `cannot pin worker` means the CPU set changed under it: it runs unpinned
  (slower, still correct).
- Memory: about 26 KiB per idle connection: size the host for the connection cap.
- Kernel settings (open files, `somaxconn`, `tcp_max_syn_backlog`, ephemeral ports) are in
  `deploy/`; with per-core listeners `backlog` applies to each core's listener.

## Several nodes in development

Use a separate shared SurrealDB mailbox database with the same idempotency secret on
every delivery node. Use different databases for unrelated test runs. HTTP submissions
use the delivery nodes configured in `api.send.nodes`. Each node must have a private
link listener, a matching certificate name and `senders = ["api."]`. The API uses the
same namespace and database name for discovery. The API has no mailbox credentials.

## FoundationDB delivery

Use a fresh isolated cluster for validation. This release has no mailbox
import or downgrade path. Keep the prior fleet and its data intact. The
Ansible preflight defaults to blocked. It assumes an externally managed
FoundationDB deployment and compatible clients.

1. Build the opt-in Linux amd64 image with
   `docker build -f deploy/docker/fdb.Dockerfile -t songbird-delivery:fdb .`.
   For a native build, install the matching 7.3 client library and Clang,
   then run `cargo build --locked --release -p songbird-delivery --features foundationdb,jemalloc --bin songbird-delivery`.
   Use a versioned release containing that binary and library. The default
   developer image lacks the adapter. Never enable the `fdb-trial` feature on a fleet.
2. Provision healthy triple replication across independent failure domains.
   On each edge host place `fdb.cluster`, `ca.pem`, `client.pem` and
   `client.key` under `/etc/songbird/foundationdb`. All coordinator addresses
   must end in `:tls`. Use a dedicated FDB CA and separate client identities.
   Restrict the key to UID 65532, mode 0400. Mount the directory read-only.
   Distribute updated cluster files before changing coordinators.
3. Generate one independent 32-byte hex `fdb_master` in SOPS for all delivery
   nodes and preserve it across upgrades. The first start writes a sealed
   store identifier in the prefix and pins it in the account registry.
   A mismatch means stop and check the cluster, prefix and secret.
   Do not reset the pin to bypass a failed check.
4. Configure direct routing on delivery and API. Discovery uses
   `songbird` and `mailbox` as the namespace and database. Delivery nodes
   accept API submissions on 9211, worker requests on 9212, and peer
   notifications on 9213. All three are Compio mTLS binary links.
5. Check every rendered configuration with `--check-config`. Start an
   isolated canary and verify `/readyz`, the reported driver, enrollment,
   offline catch-up, delayed ACK, key rotation, device deletion and a
   host-loss drill. Startup checks cluster health, replication and the
   registry pin. Continue monitoring cluster health after startup.
6. Only after a coordinated v2 upgrade and a verified migration or clean
   initial deployment, set `songbird_fdb_ready: true` in inventory. Clients
   must complete their first authenticated v2 connection before receiving
   stored messages. Missing keys make the whole fan-out retryable. Neither
   the server nor a newly generated device key can recover the old seed.

A successful deletion check describes the live keyspace. ACK releases
entries and shared-body references. Forget removes device indexes, keys
and chains. Shared bodies stay until the final reference disappears.
Global idempotency records, erasure epoch and commit markers have separate
lifetimes. Physical pages, snapshots and backups may retain old data.
Never restore a stale mailbox over an active deployment. Rehearse recovery
with the registry generation, client seeds and resend logs in isolation.

### Investigating slow mailbox commits

Compare `songbird_delivery_store_seconds` with
`songbird_delivery_fdb_commit_seconds` on the private metrics endpoint.
The second histogram records one successful commit per transaction containing
new mail. It excludes read-only replays, failed attempts, ACKs and lease writes.
The first measures individual WebSocket sends and includes more work. Compare
trends across time windows instead of subtracting their percentiles.

- For slow commits, correlate the same time window with the transaction logs'
  `TLogQueueCommitSlow` events, `AsyncFileKAIOSyncLatency` where available,
  storage queue depth, device latency and filesystem journal waits. Separate
  transaction log and storage I/O on independent physical media. Placing two
  processes on one saturated volume still shares its write stalls.
- For slow sends with fast commits, check queueing, retry counts, read versions,
  key enrollment and the number of recipients. Reproduce with the
  [isolated Compio trial](../../trials/fdb-mailbox/README.md#replicated-shared-body-latency).
- Measure after a restart as well as under steady traffic. A healthy replication
  status alone does not bound latency. The [Linux I/O trial](../reports/2026-12-31-shared-commits.md)
  covers a version-specific alternative to evaluate on a staging clone. Keep
  production server defaults until a representative restart, sustained load,
  disk growth and host-loss test pass. Never weaken sync or replication.

## Routing between nodes

`[delivery.router] backend` says how a stored envelope reaches a session on another node. Every
delivery node, and `api` (`[api.send] router`), must use the same one.

- `valkey`: each node subscribes to its devices' keyed channels; every envelope crosses Valkey.
- `direct`: nodes ask each other over mutual TLS (`[delivery.router.direct] listen`, port 9213 in
  deployments, open between the edge hosts). Valkey only lists which nodes are up. Needs
  `[delivery.cluster]` for the certificate and for `senders = ["api."]`.

**Changing it** needs every delivery node and `api` stopped at once: nodes on different backends
do not reach each other, so a mixed cluster delivers across nodes only when a device next drains
its mailbox (its reconnect, or the safety sweep). Nothing is lost.

With `direct`:

- **A node dies or is cut off**: the first send that asks it waits up to 500 ms, later ones do not
  wait. Devices it held reconnect elsewhere. Each other node remembers which devices it could not
  announce to there and says so when the node answers again; it keeps trying, at most a second
  apart, while the node is listed or answers.
- **Two nodes cannot reach each other, but others reach both**: a device that moved between the
  two may keep its old session until they can talk again, and announcements may go to that one.
  When they can, the old session closes and the new one drains. Check port 9213 and both nodes'
  certificates.
- **Valkey is down**: nodes that know each other keep routing. A node that starts meanwhile fails
  to start; one that stops is forgotten once it does not answer.
- **A new node** is known to the others within about half a second. Sends in that window to a
  device already on it count as offline (a push wakes it), and it drains when they meet.
- Log at start: `direct router joined peers=N`. `peers` below the number of other nodes means one
  did not answer within 3 s of the start.

### Device ownership for ephemeral batches

With direct routing and a FoundationDB mailbox, `[delivery.router.direct] fdb_owners`
defaults to true. Use the same mailbox prefix and master key across nodes. API instances
receive no database credentials. Update delivery first and API second. A capability
probe on the peer link selects grouped routing. Mixed fleets and failed lookups
use bounded peer discovery. Set `fdb_owners = false` on delivery to roll back to that
path. Remove the option before downgrading to a binary that predates it.

Lease writes are asynchronous on four bounded Compio queues per node. A connection
can move before its row commits. Takeovers update peer hints immediately. The owning
node checks its live table before delivery. A stale hint can lose a best-effort update.
Durable messages always retain their own mailbox and reconnect guarantees.

Renew every 30 seconds in transactions of up to 256 devices. Allow for one lease
rewrite and an expiry-index replacement per connection per interval. Logical expiry
is 90 seconds. Synchronize clocks on all nodes. A running lease worker sweeps up to
4,096 expired rows per interval. After disabling every worker, orphan rows remain
until cleanup resumes. Forget removes both indexes transactionally. Do not copy
routing records to a different cluster or use them to populate user-facing status.

## Overload: connections refused (close 4101)

- Detection: `connections_refused_total` rising; clients report 4101 with a retry hint.
- Impact: new connections wait and retry with backoff; connected devices are unaffected; nothing
  is lost (mailboxes hold everything).
- Immediate actions:
  1. Check `connections_open` against `[delivery.session] max_connections` and the accept rate
     against `accepts_per_sec`.
  2. After an outage, a reconnect storm is expected: let the token bucket pace it. Do not raise
     the limits during the storm.
  3. If the cap is reached in steady state, add capacity (more cores or more nodes) rather than raising the cap past what the host can hold.
- Verification: `connections_refused_total` flat; load-generator `reconnect` scenario passes the
  checker against the same configuration.

## Slow consumers (close 4100) and lag

- Detection: `slow_consumers_total` (a socket made no write progress for `write_timeout_ms`,
  default 30 s); `window_full_total` (a device has `max_unacked`, default 256, envelopes in flight
  and delivery to it paused until it acknowledges); `routes_lagged_total` and `drains_total` (a
  session's inbox overflowed and it caught up from the mailbox).
- Impact: the slow device reconnects and drains its mailbox; nobody else waits (invariant 5).
- Immediate actions: none for isolated cases. A fleet-wide rise points at the network path or at
  the server's own write capacity: check CPU and `delivered_*` rates.
- Verification: `inv5_slow_client_never_slows_anyone_else` reproduces the mode.

## Store unavailable

Check readiness, database health, disk space and the private submission listeners.
On timeouts clients retry with the original idempotency key. A missing reply can
mean a successful commit. Never acknowledge a send solely on successful routing.

## `valkey-hot` unreachable: channel posts at the per-node rate

- Detection: `delivery_channel_rate_local_only_total` and `api_channel_rate_local_only_total`
  rising; the message-request gate refuses requests and broadcasts as unavailable at the same
  time (it fails closed).
- Impact: posts to private channels are no longer held to one budget across the cluster. Each
  node admits a channel's posts at the class's rate (1 a second, burst 10, by default), so a
  channel posting through N nodes gets up to N times its class. Each post waits at most
  `CHANNEL_GATE_WAIT` (250 ms) for Valkey before the node decides alone. Group messages and
  ordinary sends are unaffected. This is chosen over refusing every channel post: channel
  admins are authorized posters, each also under their device's own budget.
- Immediate actions: restore `valkey-hot` (container status, memory, TLS certificates). The
  connections heal on the next command; nothing needs a restart.
- Verification: the counters stop rising; `without_valkey_the_per_node_budget_decides_alone`
  (unit) and `a_channels_rate_class_is_shared_by_the_websocket_and_http` (live) describe both
  modes.

## Authentication failures (close 4000) or timeouts (4102)

- Detection: `auth_failures_total`, `auth_timeouts_total`.
- Impact: affected devices stop reconnecting (4000) and must re-register; timeouts back off and
  retry.
- Immediate actions: a sudden fleet-wide rise of 4000 after a deploy means a server-name or
  directory mismatch: roll back (`deploy-and-rollback.md`). A rise from few sources is probing:
  rate limits handle it; firewall at the edge if it persists.

## Deploy drain (close 4200)

- Detection: expected during rollouts; `connections_open` falls on the draining node.
- Impact: clients reconnect within ~0.5 s, to any node; nothing is lost.
- Procedure: SIGTERM; the server stops accepting, closes every session with 4200 at random times
  within `drain_window_ms` (default 2 s, must be below `shutdown_grace_secs`) and exits 0.
- Verification: `graceful_drain_closes_with_4200`; the smoke test's SIGTERM check.

## Sealed delivery and deferred verification

Deploy the API before the native clients. With profiles configured, the API now defaults to
sealed delivery. Provision the same franking key reference as delivery in `[api.send]` and
run the API configuration check before restarting. An existing profile-only deployment must
either supply the send configuration or explicitly opt out. Opting out can identify senders
on clients that allow fallback and prevents strict clients from sending.

For stalled directory checks, check the worker's publishing progress, Valkey health and
the aggregate status codes. A 429 can affect an entire shared network. A 503 can indicate
a missing directory or unavailable budget store. Restore the service and allow the delayed
queue to retry. Check the release log and VRF pins against the release manifest. Investigate
fork notices independently. Keep the last signed head and the pins intact. Never log request
bodies, credentials, IDs or IPs, or retry public reads over a signed connection.

The unsigned budget uses the immediate TCP peer. On the TestFlight VPS, Traefik
terminates HTTPS, so multiple testers can share the proxy's range budget. Check
aggregate 429s before increasing the beta population. Never trust a client-supplied
forwarding header as a source address.

For missing linked copies, check the delivery connection and whether the app was suspended.
Sent transcripts are best effort and skip stale or removed messages. Check primary delivery
separately before considering any resend.

### Releasing to every tester

One command builds both apps, checks their keys, uploads them and gives them to every tester:

```bash
python3 scripts/release-testers.py bump     # raise both build numbers, then commit them
python3 scripts/release-testers.py all --notes notes.txt
```

`notes.txt` is what testers read, at most 500 characters. Say so there when a build can't talk to
older ones. `ios` or `android` in place of `all` releases one app; `check` only reads, and says who
has what.

- **iPhone:** every TestFlight group gets the build, the public link's included. That group waits
  for Apple's beta review, which the script asks for. Apple tells those testers once it's approved.
- **Android:** the internal testing track. Google may take only a draft from the API until the
  store page has passed its first review. The script then says so and ends with an error: publish
  the draft in the Play Console.

After a failure or a lost connection, run the same command again. It asks both stores what they
have and does only the rest. Logs of the build steps are in `target/release-testers/`. The server
is separate: deploy it first when the apps need it.

One-time setup, by the owner. Both keys can publish to testers, so they stay out of the repository
and of CI, readable only by you (`chmod 600`; the script refuses them otherwise):

1. App Store Connect › **Users and Access › Integrations › App Store Connect API › Team Keys**:
   generate a key named "Tester releases" with the role **App Manager**. Put the downloaded
   `AuthKey_….p8` in `~/.songbird-secrets/appstore/`, and the Issuer ID shown above the list in
   the file `issuer` beside it. Apple gives the key only once. Signing uses the account signed in
   to Xcode, not this key.
2. Google Cloud: enable the **Google Play Android Developer API** in a project, create a service
   account without any project role, and save a JSON key as `~/.songbird-secrets/play-release.json`.
   Play Console › **Users and permissions › Invite new users**: invite the service account's
   address, for the app Songbird only, with the permission to release to testing tracks.
3. `brew install xcodegen gradle cmake protobuf`, then `python3 scripts/release-testers.py check`.

To take access away, revoke the key in App Store Connect, or remove the service account's user in
the Play Console.

### TestFlight and rollback

The release script does steps 1 to 3 below. They are here for a build by hand.

Build the iOS core before archiving. The app and notification extension link the
last generated iOS library. With `SONGBIRD_DEV_BACKEND` unset, `scripts/build-core.sh ios`
defaults to TestFlight. Prefer `scripts/build-core.sh ios testflight` in automation
because it rejects a development backend. Both use the release profile and retain
up to four idle sealed connections per HTTP client.

1. Run `python3 scripts/check-testflight-kt.py` offline. The build runs this too.
   The transparency manifest contains the server name and the public log and VRF keys.
   The separate `config/testflight/token-1.hex` is the public issuance key for
   backup passes and plan tokens at `https://api.songbird.chat`. Verify its ID
   and fingerprint independently against deployment records before release.
   Leave `SONGBIRD_KT_LOG_KEY` and `SONGBIRD_KT_VRF_KEY` unset. If provided,
   both must match. Never put private key material in build settings.
   `config/testflight/push-public.hex` is the push service's public key: the
   deployment's `push_public_key`, copied over a trusted channel. A release build
   stops without it, because a closed app would then stay silent about private
   groups. After a new push key, publish an app with it before the old one goes.
2. Before distributing, confirm the API supports the limited unsigned reads in
   §4.9. Run `python3 scripts/check-testflight-kt.py --live` to compare its public
   responses for both the transparency pair and the current token key. An
   unknown ID or key stops the check. Follow [key rotation](billing.md#rotating-the-token-keys)
   for planned changes. Never accept a replacement automatically.
   HTTP 401 means the unsigned read was denied.
   Hold the rollout until the matching API is in place. A mismatch requires
   independent verification of the deployed log and publisher configuration
   over a trusted channel. Never copy a replacement pair from the HTTP response.
3. After archiving, check the linked executables with
   `python3 scripts/check-testflight-kt.py --app /path/to/Songbird.xcarchive/Products/Applications/Songbird.app`.
   Both the app and notification extension must contain the reviewed manifest.
   If either check fails, rebuild the core and archive again from the same checkout.
4. Use a test account to verify a published device list and an audit across a
   second epoch. The key check alone cannot confirm publication or proof validity.
   A failed read leaves the advisory check queued. The app never retries it with
   identifying credentials. Plan key changes and continuity of stored heads
   before replacing pins or switching the server.

If connection pressure or tail latency increases, rebuild with
`scripts/build-core.sh ios testflight-single` and no development backend. This
selects one idle slot with the same isolation and public pins. Explicit
`ios release` uses separate compile-time keys. Re-archive and distribute the new build
to roll back. Changing server settings cannot switch the client's slot count.
