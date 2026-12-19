# Shard-local Compio client trial, 2026-12-18

The [client crate](../../crates/compio-clients/README.md) is a local experiment on
base `3cb726fa` with the earlier transport trial present. No service links the new
clients. Redis Pub/Sub remains the notification transport. This experiment adds
no peer mesh and changes no mailbox, device acknowledgement or deletion policy.

## Linux handoff

The [Linux gateway prompt](../prompts/02b-linux-gateway.md) describes the
next experiments. The isolated `codex/compio-linux` branch omits the HTTP
migration. Its lockfile has 38 unvetted dependencies and the same slotmap
license check remains open. Counts below describe the original trial.

## Findings

On native loopback, packed Compio PUBLISH processed 1.91× as many single publishes
and 1.52× as many batched publishes per second as the redis-rs comparison.
The VM path narrowed the difference and single packed PUBLISH had worse p99 there.
Persisted Iggy append rates were within run variation. Keep the SDK and service
defaults pending measurements under real delivery load.

### Native Valkey 8.1.12

| Client | Batch | p50 µs | p99 µs | Items/s |
|---|---:|---:|---:|---:|
| redis-rs | 1 | 31.7 | 56.3 | 30,636 |
| Compio commands | 1 | 16.9 | 33.9 | 58,346 |
| Compio packed | 1 | 16.7 | 25.2 | 58,468 |
| redis-rs | 32 | 41.2 | 59.7 | 740,970 |
| Compio commands | 32 | 29.3 | 41.2 | 1,080,350 |
| Compio packed | 32 | 27.7 | 40.5 | 1,129,486 |

### Forwarded VM ports

| Operation | Client | Batch | p50 µs | p99 µs | Items/s |
|---|---|---:|---:|---:|---:|
| Publish | redis-rs | 1 | 139.5 | 289.1 | 6,560 |
| Publish | Compio commands | 1 | 119.9 | 236.5 | 7,864 |
| Publish | Compio packed | 1 | 118.1 | 314.9 | 7,622 |
| Publish | redis-rs | 32 | 187.7 | 374.1 | 158,689 |
| Publish | Compio commands | 32 | 204.9 | 390.9 | 155,684 |
| Publish | Compio packed | 32 | 178.9 | 359.3 | 168,968 |
| Persisted append | Iggy SDK | 1 | 877.0 | 1,772.0 | 1,066 |
| Persisted append | Compio | 1 | 892.3 | 1,795.1 | 1,047 |
| Persisted append | Iggy SDK | 32 | 1,072.5 | 2,259.1 | 28,043 |
| Persisted append | Compio | 32 | 1,053.5 | 2,253.6 | 28,302 |

## Method

- Client host was an Apple M5 Pro, arm64, macOS 27.2.1, Darwin 27.2.0,
  rustc 1.99.1, Cargo release profile. Compio used polling. The SDK used
  a current-thread Tokio runtime. Both included runtime entry per timed call.
- The second environment used the same host client with ports forwarded to
  an eight-vCPU Podman VM, Linux 7.2.7-200.fc44.aarch64. The repository's
  Compose images were Valkey 9.1.3-alpine3.24 and apache/iggy:0.10.0.
  The Iggy Rust SDK and binary protocol crates were both 0.12.0.
- [Comparison code](../../crates/compio-clients/examples/compare.rs) and
  [raw run summaries](compio-clients.csv). Two passes, forward then reverse
  engine order within each pass. Each table cell is the median of four
  per-engine measurements. Each measurement used 5,000 timed batches on the
  host or 1,000 through the VM, after 20 publish or five append warmups.
  Percentiles measure whole batches. Throughput divides total items by summed
  timed call durations. These are closed-loop rates with one outstanding batch.
- Authenticated local TCP, one connection per client, 256-byte synthetic payloads.
  PUBLISH used no subscribers and checked every count. Both general paths used
  prebuilt commands. The packed path encoded channel and payload directly into
  a reusable buffer. The Redis benchmark used the direct client, bypassing the
  optional Crossfire manager. Iggy used one persisted partition, one producer
  sequence across both implementations and verified every returned base offset.
- For Iggy, the Compio client logged in, discovered the partition, appended,
  polled the payload and explicitly stored a consumer offset. The SDK independently
  read the same payload and offset before timing. The wire client uses the
  pinned 256-byte VSR headers and explicit checkpoints. Polling borrows received
  bytes. Encoding outbound messages still copies bytes into a contiguous buffer.

## Checks and remaining work

The unit test, 14 contract tests and documentation example passed. The separate
three-primary fixture passed on both Redis 8.10.2 and Valkey 8.1.12. It exercised
real MOVED responses, slot discovery, ordered results for 128 keys, classic and
sharded Pub/Sub, refcounts and resubscription. ASK was exercised with a scripted
server. Other fixtures covered TLS name validation, malformed frames, queue
saturation, cancellation, command restrictions and incomplete slot maps.

Clippy passed with warnings denied for the standalone and comparison targets.
The standalone normal dependency tree excluded Tokio and the Iggy SDK. The
`uring` feature compiled on macOS. A Linux client run is still required.

Workspace cargo-vet reported 42 unvetted versions including six added here
(`compio-tls`, `futures-rustls`, `crc16`, `crossfire`, `crossfire-utils`,
`pointers`). Cargo-deny passed advisories, bans and sources and rejected the
pre-existing `slotmap 1.1.1` Zlib license. No policy exceptions were added.

No WebSocket delivery, TLS load, real subscriber fanout, multi-core scaling,
allocator profiling, flamegraphs, fuzz campaign or Iggy failover measurements
were performed. The benchmark cannot establish zero-copy or lock-free operation
throughout the stack. Before adoption, exercise those paths and compare p99
under queue pressure, subscription churn and broker restarts.
