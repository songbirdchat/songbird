# Sealed sends under load: the api path, measured (D-0352)

Date: 2026-12-17. Asked by the owner: can the api carry the beta's peak now that contacts write
sealed (D-0330, D-0332), and should sealed sends use a long-lived anonymous connection, as Signal
does, instead of short bursts?

## What was built

- `songbird-loadgen sealed-seed`: writes accounts straight into the registry (SurrealDB), one
  device each, with a closed profile and its access key, so the api checks a real key on every
  send and delivery authenticates the devices from the registry, as deployed.
- `songbird-loadgen sealed`: people in conversations. Each writes to one partner at exponential
  intervals (`--gap-secs`): a typing batch (`PUT /v1/ephemeral/sealed`), the message two seconds
  later (`PUT /v1/messages/sealed`, franked), then the partner's delivered and read receipts
  (silent sealed sends). The requests are the ones app-core sends. Three connection modes:
  - `fresh`: a new TCP and TLS connection per request (D-0330);
  - `burst`: reused while the device keeps sending, closed after 8 s unused or at 60 s (D-0332,
    the apps today);
  - `kept`: one connection per device, reopened only when the server closes it (Signal's
    anonymous socket, as far as HTTP/1.1 stands in for it).

  TLS resumption is off in every mode, as on the apps' unlinked connections. `--endpoints` spreads
  devices over several source addresses (the api budgets sealed sends per address range), `--ws`
  connects every device to delivery as a receiver, `--storm-at` drops them all at once.
- `bench/sealed/stack.sh`: the real `songbird-api` and `songbird-delivery` binaries, TLS from
  songbird-admin's CA (ECDSA P-256), sealed sender on, the api's send path linked to delivery
  (`[api.send]`, as deployed), the registry in SurrealDB, the compose stores.
- `bench/sealed/suite.sh`: one run with each process's CPU time read before and after (an idle
  stretch first is subtracted), written to `results/<name>.json`.

## Machine

Apple M5 Pro (18 cores), 48 GB, macOS 27.2.1. Stores in Docker on the same Mac (SurrealDB 4.0.1,
Valkey, Iggy on Docker's virtual disk). api and delivery native, release builds. The load
generator on the same machine (6 to 8 threads).

What this machine does not say:
- **Message latency.** Iggy writes to Docker's virtual disk, whose flushes are slow (P02-M7 saw
  9 ms per fsync on a Mac VM). Messages take 5 to 23 ms here while typing, which is not stored,
  takes 0.5 to 1.6 ms. Durable latency is the go-live check on the server's NVMe, as planned.
- **A server core.** One M5 Pro performance core is faster than one core of the servers being
  considered; budget about 1.5× the CPU figures below.
- macOS's accept queue is 128 deep (`kern.ipc.somaxconn`) against 4096 on Linux, and one address
  has about 16,000 ephemeral ports, which limited the WebSocket receivers to runs of up to
  7,500 people.

## Two production bugs found, fixed here

### 1. Every sealed send scanned the whole device table

`Registry::access_keys`, called on every 1:1 sealed send, found the recipients' devices with
`SELECT VALUE account FROM device WHERE meta::id(id)[0] INSIDE $ds`. That filter is on the record
ID's contents, which no index covers, so SurrealDB read every device:

| 30,000 devices, SurrealDB idle | Time |
|---|---|
| The old query | **16.4 s** |
| The same lookup by record ID (`device:[$d]`) | **0.58 ms** |

At 2,000 devices it cost about 6 ms per send. At 30,000, the beta's size, every sealed send
timed out (503) after 5 s, and the stuck queries starved the api's other SurrealDB work
(directory, entitlements and outbox polls all timed out). **Sealed sends stop working at beta
size.** Fixed: each device is read by its record ID in one round trip
(`array::map($ds, |$d| SELECT … FROM ONLY device:[$d] …)`), same rules (enabled, not pending,
each account once). Tests: `profile_live` (4), `send_api` (9), the A2 gate's four sealed tests.

### 2. The api's connection cap was below the beta's need

The api closes any connection past `max_connections` before TLS (`server.rs`), and the default
was 4,096. Burst connections stay open up to 8 s after the device's last send, so the open count
is about handshakes per second × 8 to 10 s: **12,236 at the beta's peak** (measured below). With
15,000 people writing every minute, the old cap refused 633 to 14,394 connections per run
(`tls handshake eof`, `connection reset by peer`). With the cap raised, none were refused.

Each open TLS connection costs about **36 KiB** in the api (236 MB resident with 4,764 open,
against 62 MB idle; 542 MB with 12,236). Default raised to **65,536** (about 2.3 GB at most).
Deployments already allow 1,048,576 open files per container (`open_files_limit`).

## Results

### Connection modes, same traffic

250 messages/s, people writing every ~10 s, typing and two receipts, 60 s:

| Mode | Requests/s | Handshakes per request | api µs per request |
|---|---|---|---|
| burst (today) | 770 | 0.125 | 131 |
| fresh (D-0330) | 779 | 1.000 | 233 |
| kept (≈Signal) | 779 | 0.096 | 128 |

From these: about **115 µs per request plus about 115 µs per TLS handshake** in the api.

### How fast people write

250 messages/s, no WebSocket receivers, 90 s:

| Gap between a person's messages | burst: handshakes/req, µs/req | kept: handshakes/req, µs/req |
|---|---|---|
| ~10 s | 0.113, 157 | 0.084, 137 |
| ~30 s | 0.296, 162 | 0.268, 158 |
| ~60 s | 0.389, 172 | 0.369, 167 (cap raised) |

`kept` saves little because the api itself closes a connection after 10 s without a request
(hyper's header timeout). A true Signal-style socket, kept for the whole session, would bring
handshakes to about zero.

### Where one api thread runs out

The api runs on one thread (`crates/service`: a current-thread Tokio runtime). Ramp in `fresh`
mode, a handshake on every request, one receipt per message, three source addresses:

| Messages/s | Requests/s | api CPU | µs per request | Typing p50 / p99 |
|---|---|---|---|---|
| 400 | 916 | 0.21 cores | 233 | 0.9 / 2.1 ms |
| 800 | 1,821 | 0.35 cores | 194 | 1.1 / 3.6 ms |
| 1,100 | 2,508 | 0.43 cores | 173 | 1.2 / 4.5 ms |
| 1,400 | 3,180 | 0.54 cores | 171 | 1.6 / 8.9 ms |

No refusals or errors. The per-address budgets (1,000 sealed sends per second per range) stopped
the ramp before the thread did; at this cost one M5 Pro core would carry about 5,900 requests/s
with a handshake on every request.

### The beta's peak, today's design

`burst`, 1,000 messages/s target (872 sent), typing, two receipts, people writing every ~20 s
(20,000 people), three source addresses, 120 s:

| | |
|---|---|
| Requests | **3,503/s**, 0 refused, 0 errors |
| TLS handshakes | 795/s (0.23 per request), p50 0.6 ms, p99 4.0 ms |
| api CPU | **0.33 cores** (93 µs per request) |
| Open api connections | 12,236 |
| api resident memory | 542 MB |
| delivery CPU | 0.12 cores |
| Typing p50 / p99 | 1.3 / 6.5 ms |
| Message p50 / p99 | 22.5 / 88 ms (Iggy on Docker's disk; see Machine) |

## Decision: keep the burst connections (D-0332)

A Signal-style anonymous socket would save the handshakes: at the beta's peak 795/s × ~115 µs, about
0.09 of the api's 0.33 cores, so roughly a quarter of its CPU. Against that:
- it ties every sealed send of a session together on one connection, which the burst design was
  built to avoid (D-0332);
- it keeps one connection per online device, all 30,000 at the beta's peak instead of 12,236, and
  needs a WebSocket endpoint on the api, which has none (HTTP/1.1 connections close after 10 s);
- the CPU it saves is not where the limits are. Even a handshake on every request (D-0330's
  original design) carried 3,180 requests/s on half a core.

Keep the burst design. Recorded as D-0352.

## Open risks and follow-ups

1. **The api uses one core.** It carries the beta's peak at 0.33 of an M5 Pro core (about half a
   server core), so about 2× headroom, shared with every other api request (registration,
   profiles, prekeys, media grants, presence, calls). Production should run the api on several
   cores (the multi-threaded Tokio runtime, or delivery's per-core runtime with `SO_REUSEPORT`) or
   on several api nodes, before traffic passes the beta's.
2. **Two more record-ID scans**, on cold paths: `remnants` and `device_remnants`
   (`meta::id(id)[0] IN $ds` on `device`), used when checking that a deletion left nothing behind.
   Not per message, but each reads the whole device table.
3. **The device directory is reloaded whole** by the api and delivery whenever its version
   changes (every registration or device change). Counting 30,000 devices took 3.7 s on this
   SurrealDB. At the beta's sign-up rate that is a reload most seconds, on both services.
4. **Durable latency and the server core**: `bench/sealed` on the beta server, beside P02-M7's
   go-live checks.
5. The reconnect storm with sealed traffic together was not run here: 20,000 receivers need more
   ports than one Mac address has. P02-M7 measured the storm on delivery alone (30,000 back in
   15.5 s); delivery and the api are separate processes.

## Reproduce

```bash
bench/sealed/stack.sh <work dir> start          # API_LISTEN='[::]:9443' for --endpoints
songbird-loadgen sealed-seed --accounts 30000 --concurrency 16 --out <work dir>/keys
bench/sealed/suite.sh <work dir> <seeds> beta-peak-burst --mode burst --rate 1000 \
  --gap-secs 20 --secs 120 --threads 8 \
  --endpoints '127.0.0.1>127.0.0.1:9443,192.168.0.115>192.168.0.115:9443,::1>[::1]:9443'
bench/sealed/stack.sh <work dir> stop
```
