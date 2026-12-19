# Axum and Compio transport trial, 2026-12-18

> Historical measurements from a combined checkout. The Linux experiment
> branch includes the Compio transport only. The Axum migration and the
> separate app outbox fix are outside its scope.

This records the original split adapter. See the [native follow-up](native-compio.md)
for the current implementation, corrected group workload and TLS measurements.

[D-0359](../DECISIONS.md#d-0359--local-axum-routing-and-compio-websocket-trial)
is local to the branch based on `3cb726fa`. The open PR checks cover the
earlier code. This trial has no remote CI result.

## Checks

- The API passed all 106 active tests under the CI nextest profile. The
  manual media benchmark stayed ignored. On macOS the extra loopback
  addresses could not bind. Two attachment tests inject those secondary
  peers into the router. Linux continues to use TCP for every peer.
- The default delivery library passed 8 tests and the runtime passed 4.
  Delivery with `compio-ws` passed 9, including a partial incoming frame
  interrupted by an outbound delivery. The upgrade tests cover the path,
  subprotocol and bytes arriving with the HTTP headers.
- The final local stack run passed chat settings, notification delivery and
  the pinned development CA test with a message and attachment. The first
  photo in `chats_settings` timed out once before the changes and twice with
  Compio in earlier runs. The cause remains open.
- Formatting, Clippy with warnings denied and cargo-deny passed.
  `cargo vet --locked` still reports 37 unvetted versions. The existing
  trust policy and exemptions are unchanged.

## Delivery measurements

Apple M5 Pro, arm64, macOS 27.2.1, Darwin 27.2.0. Release builds,
one delivery worker and one storage thread, in-memory backend, plaintext
loopback. Each row is one fresh server with 64 synthetic devices. The
load generator used four threads, 256-byte messages, eight seconds at
2,000 target sends/s and a ten-second settle allowance. The group has
eight members including the sender. Latency is client send to delivery.

| Scenario | Runtime | Sends/s | Retries | Delivered | p50 µs | p99 µs |
|---|---|---:|---:|---:|---:|---:|
| Steady | Tokio | 1,998 | 0 | 15,991 | 108 | 268 |
| Steady | Compio | 1,999 | 0 | 15,999 | 157 | 370 |
| Group | Tokio | 955 | 4,347 | 53,760 | 89,289 | 110,848 |
| Group | Compio | 955 | 4,300 | 53,760 | 89,361 | 110,883 |
| Reconnect | Tokio | 1,991 | 219 | 15,927 | 109 | 3,249 |
| Reconnect | Compio | 1,990 | 241 | 15,923 | 178 | 14,426 |

All six checker runs delivered exactly the expected messages with zero
duplicates, sequence errors or FIFO violations. Each reconnect run had 103
connection aborts. Both group runs fell short of the target send rate.
The measurements cover delivery only. API throughput remains unmeasured.

For comparison, the standalone `bench/runtime-echo` harness on the same
machine used one worker, 128 connections, four messages in flight per
connection, 256 bytes and ten seconds per run. In run order, throughput
in messages/s and p99 in µs were Tokio 431,200 / 1,590, Compio 375,581 /
2,227, Compio 379,615 / 1,971 and Tokio 422,103 / 1,735.

## Before changing the default

Keep Tokio. The Compio adapter copies incoming bytes and sends each frame
individually. Profile those costs and repeat on target Linux hardware
with TLS, production storage and multiple workers. No flamegraph was
collected in this trial. Run Autobahn against Compio explicitly since the
existing harness uses Tokio. Resolve the dependency reviews and investigate
the intermittent photo timeout before rollout.
