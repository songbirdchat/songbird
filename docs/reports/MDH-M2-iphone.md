# M2 on a physical iPhone

2026-12-18 · D-0354 · [M2 gate](MDH-M2.md)

## What ran

A temporary development app ran the two versions of `crates/session/src/http.rs`
in the same process on an iPhone 18 Pro Max running iOS 27.3. The Mac ran Darwin
27.2.0 on arm64 with Xcode 27.3. The app stayed in the foreground. The test used
synthetic bytes and its own app container.

The transport isolated sends using different access keys in both runs. Keeping
one key cost the same number of TLS bytes on average. Alternating keys on every
send cost 3.6 times as much data. The battery result is inconclusive.

| Version | SHA-256 of the HTTP source |
| --- | --- |
| Base at `26657607` | `4179bc05bf695547e46ac568fc4a4020bc4c2dc27b7bf0bd155f008339328f84` |
| M2 working tree | `8f2b0e8ac625f1dc6df0d61c5e7d64ff7592da60559a6f17791f313adfa0ad58` |

Both modules ran in a release-mode Rust static library for `aarch64-apple-ios`.
Each phase created a current-thread Tokio runtime and a fresh HTTP client, with
no proxy or usage counter. Only the test server's ephemeral certificate was trusted.
The harness used rustls's safe default protocol versions. Songbird's production
client explicitly selects TLS 1.3.
The Mac served HTTP/1.1 over TLS on the private LAN using Python with OpenSSL 4.1.1.
The server disabled session tickets. This test cannot establish that the client
rejects resumption when tickets are available. See the session tests for that check.

## Workloads

After a connectivity check, the order was base, M2, M2, base. Each pass ran the
following seven-second phases in order. Active phases scheduled 28 primary PUTs at
250 ms intervals with a 1,024-byte body, a synthetic 32-character access key and
`Request::burst()`. The server returned HTTP 200 with a two-byte body.

1. **Idle** created the runtime and client without sending a request.
2. **Same** used one access key for the whole phase.
3. **Alternating** switched between two keys on every send.
4. **Reconnect** called `end_burst()` before each block of four sends. The
   network itself stayed up.
5. **Linked** added a second 1,024-byte PUT on the ordinary pool after every
   primary response, immediately on base and after 80 ms on M2. This artificial
   delay kept the copies within the accelerated workload. The production timer
   ranges from 250 to 1,270 ms and runs independently.

The server counted bytes in both directions at its TLS boundary on connections
with completed requests. Counts include handshakes and exclude TCP/IP, link-layer
overhead and retransmissions. The client timed each primary request through the
response. Each phase reports nearest-rank p50 and p99. With 28 requests, p99 is
the slowest request. CPU time is user plus system time for the test process from
`getrusage`, including runtime setup and teardown.

## Plugged in

All 560 requests completed. Xcode's Power Profiler reported no battery drain
rate while charging. [The phase data](MDH-M2-iphone.csv) includes timings and
byte counts. Below, each cell gives base → M2. Bytes and CPU are the means of
two phases per version. The latency column gives the range of the two medians.

| Workload | Handshakes | TLS bytes | CPU ms | Primary request p50 in ms |
| --- | ---: | ---: | ---: | ---: |
| Idle | 0 → 0 | 0 → 0 | 3.6 → 2.5 | — |
| Same | 1 → 1 | 38,358.5 → 38,358.5 | 14.3 → 14.8 | 15.4–15.7 → 16.0–16.1 |
| Alternating | 1 → 28 | 38,358.5 → 138,012.5 | 12.9 → 61.9 | 16.0–16.3 → 42.3–42.5 |
| Reconnect | 7 → 7 | 60,503 → 60,504.5 | 26.7 → 28.1 | 19.1–20.1 → 14.7–17.9 |
| Linked | 2 → 2 | 75,072 → 75,073 | 19.0 → 21.9 | 15.1–15.9 → 12.6–14.2 |

Switching keys cost an extra 99,654 bytes over 27 switches, about 3.6 KiB per
switch on this server. Each switch dropped the shared connection as intended.
Certificate chains, payload sizes and chat-switch frequency affect this ratio.
Two repeats are insufficient to establish a latency win in any workload.

## Unplugged

The [wireless run](MDH-M2-iphone-wireless.csv) completed another 560 requests
with the same handshake counts. In the alternating workload, mean TLS bytes
rose from 38,360 to 138,014.5 and process CPU time from 14.2 to 62.8 ms.
Primary request medians were 14.4–15.0 ms on base and 39.4–39.6 ms on M2.
The same-key workload averaged 38,359 bytes for both versions.

Xcode's Power Profiler attached to the test process over Wi-Fi. Its
`SystemPowerLevel` measures the **whole phone**. The [power samples](MDH-M2-iphone-power.csv)
use the trace start and the phone's phase timestamps to keep only intervals
entirely within one phase. Each phase retained six roughly one-second samples.
The table gives duration-weighted means across both repeats, in percentage
points of battery capacity per hour at the sampled rate.

| Workload | Base | M2 |
| --- | ---: | ---: |
| Idle | 1.83 | 2.25 |
| Same | 3.57 | 1.93 |
| Alternating | 1.99 | 2.14 |
| Reconnect | 2.01 | 1.91 |
| Linked | 2.92 | 2.00 |

Even the idle difference exceeded the alternating difference. The two base
same-key phases averaged 2.34 and 4.81 respectively. Across all workloads
the median of 60 samples per build was 1.99 on base and 1.98 on M2. Short
intervals, radio activity spanning phases, unrelated system work and wireless
profiling make it impossible to attribute a battery change to M2 here. These
rates cannot predict an hour of use.

## Scope

This isolates transport costs. It omits encryption of message content, real
accounts, the delivery socket, transparency and receipt workers, retry queues,
background wakeups, cellular radio use and a receiving device. It cannot establish
end-to-end message latency or daily battery drain. A full-client run still needs
to exercise these paths, including delivery after suspension.
