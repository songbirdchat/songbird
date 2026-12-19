# Native Compio delivery and Axum routes, 2026-12-18

> Historical measurements from a combined checkout. The Linux experiment
> branch includes the Compio transport only. The Axum migration and the
> separate app outbox fix are outside its scope.

Local follow-up to the [first trial](transport-trial.md) on base `3cb726fa`.
Keep Tokio as the delivery default. On both hosts, steady TLS p99 was
lower on Tokio. The reconnect result varied by host. The open PR checks
do not cover these changes.

## What runs where

The `compio-ws` build gives each worker a Compio runtime. The worker
registers its listener before signaling readiness. One task owns each
connection through accept, rustls TLS 1.3, the channel binding exporter,
HTTP upgrade, WebSocket frames, heartbeat, session deadlines and close.
The sockudo-ws 3.1.1 Protocol codec works directly with reusable buffers.
A pending read survives mailbox wakeups. Writes can batch frames until
the configured threshold or a session flush. A timed-out partial write
makes the connection unusable.

Service startup, backend clients including Iggy and Valkey, private links,
push and admin still use Tokio. The worker enters a Tokio handle for shared
backend code and uses shared channels and selection macros. The comparison
changes the client transport while keeping storage and routing common.

Axum routes the API, all eight billing endpoints, the calls service's
`POST /livekit` webhook and the shared `/healthz`, `/readyz` and `/metrics`
endpoints. Hyper drives the bounded HTTP/1 connections. The handlers retain
the original signed request bytes, peer address and body budgets.

## Paired release runs

Apple M5 Pro, arm64, macOS 27.2.1, Darwin 27.2.0. Linux used an eight-core
aarch64 VM on the same host, kernel 7.2.7-200.fc44.aarch64, with the server
and load generator together in an offline container. Both used Compio's
polling driver. The Linux `compio-uring` binary built and stopped before
readiness with `io_uring unavailable`. No sandbox settings changed.

Each run started a fresh server with one worker, one storage thread and
in-memory storage on loopback. The load generator used four threads,
64 synthetic devices and 256-byte messages for eight seconds plus up
to ten seconds to settle. Steady and reconnect targeted 2,000 sends/s.
An eight-member group delivers to seven peers per send. Its 512 sends/s
mean eight per sender per second, below the ten/s group limit. The earlier
2,000 group sends/s exceeded this limit. No limits changed. Every steady
and group run had zero retries.

The table gives medians of individual runs' client send-to-delivery
percentiles, in microseconds. The harness reverses engine order every round.
Mac TLS used four rounds and each other configuration used two.

| Host and transport | Scenario | Tokio p50 | Compio p50 | Tokio p99 | Compio p99 |
|---|---|---:|---:|---:|---:|
| Mac TLS | Steady | 125 | 153.5 | 334 | 421 |
| Mac TLS | Group | 168.5 | 217 | 468 | 644 |
| Mac TLS | Reconnect | 134.5 | 162 | 12,224 | 11,215 |
| Linux VM TLS | Steady | 225 | 256.5 | 855 | 906.5 |
| Linux VM TLS | Group | 312 | 339 | 1,192 | 1,197 |
| Linux VM TLS | Reconnect | 227 | 278.5 | 13,277 | 15,296.5 |
| Mac plaintext | Steady | 135.5 | 132 | 540 | 337 |
| Mac plaintext | Group | 155 | 206.5 | 419.5 | 540.5 |
| Mac plaintext | Reconnect | 116.5 | 159.5 | 16,476.5 | 6,371 |

Reconnect includes random drops and all 64 connections dropped halfway
through. Client backoff starts at 100 ms and disconnected sends retry
every 20 ms. The median time until every device reconnected over TLS
was 98.6 ms on Tokio and 101.0 ms on Compio on the Mac. In the VM those
times were 101.7 and 101.0 ms. Small differences in delivery p99 during
these disruptions should be interpreted cautiously.

All 48 runs passed. The checker counted 484,641 deliveries on Mac TLS,
242,358 on Linux TLS and 242,354 on Mac plaintext. All 969,353 expected
deliveries arrived with zero losses, duplicates, sequence or FIFO errors
and zero rejected sends. These runs precede the final correction to count
only HTTP headers when buffered data also contains a large first frame.

## Checks and limitations

- The selected CI-profile suite ran 331 tests successfully, with one
  skipped. It covered the API, billing, calls, telemetry, runtime, default
  delivery, app core and the A2 messaging suite on a disposable stack.
- Native delivery passed the pinned-CA message and attachment flow and
  notification checks. A reproducible stale-replica mismatch caused an
  outbox failure before D-0361. The regression now retains the session,
  decrypts an in-flight reply and finishes the send after catch-up. The
  real chat photo flow passed three consecutive runs. The original
  intermittent timeout's exact cause remains unconfirmed.
- Autobahn on the native Linux echo path reported 274 OK, three
  informational and 216 unimplemented compression cases in groups 12 and
  13 at the production limit. Compression is disabled. All 54 large
  group 9 cases passed with the limit raised to 16 MiB for that pass.
- After final edge-case fixes, all 130 app-core and 13 native delivery
  library tests passed. Regressions cover device ordering and key changes,
  upgrade headers followed by a large frame, a partial read interrupted by
  outbound traffic, control frames, heartbeat matching and oversize close.
- Formatting, Clippy with warnings denied and cargo-deny passed.
  `cargo vet --locked` still reports 36 versions missing `safe-to-deploy`.
  No publisher trust or exemptions were added.
- The samples do not establish peak throughput, CPU or allocation cost,
  production storage performance or REST throughput. No flamegraph was
  collected. Before a switch, profile on target Linux hardware with the
  intended driver, multiple workers, production storage and a longer load.

## Reproduce from the workspace root

Use Python 3 and OpenSSL. The temporary CA is scoped to the test clients.
Keep the two release binaries separate because Cargo reuses the output path.

```sh
cargo build --locked --release -p songbird-loadgen -p songbird-delivery --bin songbird-loadgen --bin songbird-delivery
cp target/release/songbird-delivery target/delivery-tokio
cargo build --locked --release -p songbird-delivery --bin songbird-delivery --features compio-ws
cp target/release/songbird-delivery target/delivery-compio
python3 bench/m3/transport.py --tokio target/delivery-tokio --compio target/delivery-compio --rounds 4 > target/paired-tls.jsonl
python3 bench/m3/transport.py --tokio target/delivery-tokio --compio target/delivery-compio --rounds 2 --plain > target/paired-plain.jsonl
cargo xtask autobahn --compio
```

For the Linux polling run use two TLS rounds. To require io_uring on Linux,
build with `compio-uring` and copy that binary to a distinct path. Use that
path for `--compio`. The driver check prevents a mislabeled fallback.
