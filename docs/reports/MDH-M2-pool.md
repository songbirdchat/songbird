# Four idle connections for sealed sends

2026-12-18 · D-0355 · [M2 gate](MDH-M2.md)

**Four slots are the TestFlight default under D-0356.** The pool reduced TLS traffic and median
request time for two and four rotating keys on the iPhone. The slowest
requests sometimes took longer. Battery impact remains unresolved.

## What changed

The `sealed-pool` feature on `songbird-session` keeps up to four idle sealed
connections per HTTP client. Other builds default to one. Each entry requires the
same origin and the digest of the same access key. Requests with missing or
duplicate keys do not use a slot. Signed requests, ordinary unlinked requests
and proxied sends stay outside the pool. TLS resumption stays disabled.

The fifth distinct key evicts the least recently used idle entry when its
response completes. An in-use connection leaves the pool. Concurrent sends
can open additional sockets, but at most one idle entry survives per origin
and key. Both builds now actively expire idle entries and drain all clients
on the core's loss-of-focus and delivery reconnect events. In-flight requests
can finish. Their previous generation prevents them from returning to the pool.

Same-key sends can now be linked across intervening conversations for up to
the burst lifetime. Idle expiry is eight seconds and each connection draws a
30–60 second lifetime. Closing several sockets together can reveal that they
share a client. IP addresses, timing and size remain observable. Connection
isolation alone cannot establish unlinkability.

## Method

A temporary Rust release harness ran D-0354's one-slot HTTP module and the
four-slot module in a single process, in order 1, 4, 4, 1. Each pass created
a fresh client and current-thread Tokio runtime per phase. The server used
Python with OpenSSL 4.1.1, a temporary EC certificate and session tickets
disabled. Both clients used TLS 1.3, HTTP/1.1, no proxy and no usage counter.
The benchmark compares the pre-experiment client with the whole four-slot
change, including timer and lifecycle code.

Each pass ran seven workloads. Idle sent nothing. The next four scheduled
28 requests 250 ms apart round-robin over one, two, four or five keys. Reset
alternated two keys and called `end_burst()` before each block of four.
Unpaced issued 100 sequential requests alternating two keys as fast as the
responses allowed. Each synthetic PUT carried 1,024 bytes and a 32-character
access key. The server returned a two-byte body and rejected a different key
on the same connection. No account or real message was involved.

The server counted TLS bytes in both directions, including handshakes and
excluding TCP/IP overhead. The client timed each request through the response.
Nearest-rank p99 is the maximum of 28 or the 99th of 100. Throughput divides
200 requests by the combined duration of both unpaced phases for each build.
These are transport measurements. They omit encryption of message content,
delivery to a second device and the rest of the app.

## Mac loopback

Apple M5 Pro, arm64, Darwin 27.2.0. All 960 requests completed.
[Phase data](MDH-M2-pool-mac.csv) shows 28 → 2 handshakes for two keys and
28 → 4 for four. Mean TLS bytes for the two-key phases fell from 137,682.5
to 41,897.5. Unpaced throughput rose from 1,221 to 6,961 requests/s.
Unpaced p99 was 1.756 and 1.744 ms with one slot, 1.666 and 1.918 ms with
four. These two repeats show no consistent unpaced tail-latency improvement.

## iPhone over Wi-Fi

iPhone 18 Pro Max, iOS 27.3, unplugged, foreground, Power Profiler attached
wirelessly with Xcode 27.3. The server ran on the same Mac as the loopback test.
All 960 requests completed. [Phase data](MDH-M2-pool-iphone.csv) includes
process CPU time, request timings, handshakes and separate TLS byte counts.
Each cell below gives one slot → four slots. Bytes are means of the two repeats.
Latency ranges span the two per-phase medians.

| Workload | Handshakes | TLS bytes | Request p50 in ms |
| --- | ---: | ---: | ---: |
| Idle | 0 → 0 | 0 → 0 | — |
| One key | 1 → 1 | 38,351.5 → 38,351 | 9.9–12.6 → 8.4–10.5 |
| Two keys | 28 → 2 | 137,795 → 42,009.5 | 36.3–36.6 → 8.6–9.2 |
| Four keys | 28 → 4 | 137,791.5 → 49,329 | 37.0–37.2 → 8.3–10.8 |
| Five keys | 28 → 28 | 137,795.5 → 137,720 | 35.9–39.8 → 37.7–39.0 |
| Reset | 28 → 14 | 137,788 → 86,206.5 | 36.5–41.4 → 11.3–32.6 |
| Unpaced, two keys | 100 → 2 | 492,181.5 → 131,219 | 35.9–37.8 → 8.7–8.8 |

Two alternating keys used 69.5% fewer TLS bytes. Five keys in strict rotation
evicted the next key needed on every request after warmup. Unpaced throughput
rose from 27 to 104 requests/s. The two unpaced p99s were 45.8 and 44.5 ms
with one slot and 41.7 and 40.9 ms with four. Tail latency varied widely
in the paced phases. One four-slot reset phase reached 386.5 ms, and both
four-slot same-key phases had higher maxima than their one-slot counterparts.
The results support a median improvement when switching among two to four
keys. They do not establish a general p99 improvement.

## Reverse order and battery

The [second phone run](MDH-M2-pool-reverse.csv) used order 4, 1, 1, 4 and
repeated idle, two keys, four keys and reset. All 336 requests completed.
The same handshake counts held. Across all four two-key phases per build,
the one-slot medians ranged from 36.3 to 42.2 ms and the four-slot medians
from 8.6 to 13.5 ms. The worst four-slot two-key request in the second run
took 231.6 ms, compared with 140.7 ms for one slot. Four-key and reset maxima
also increased in this run. Measure more tail samples under realistic traffic
and check the cost of retaining additional sockets before changing the default.

Xcode's `SystemPowerLevel` measures the whole phone. The [first trace](MDH-M2-pool-power.csv)
and [reverse trace](MDH-M2-pool-reverse-power.csv) retain only samples fully
inside a phase, using the trace start and phone phase timestamps. Comparing
only the four common workloads yields 48 samples per build per run. These
are duration-weighted rates in percentage points of battery capacity per hour.

| Run | One slot | Four slots |
| --- | ---: | ---: |
| First, common workloads | 4.35 | 14.21 |
| Reverse, common workloads | 2.89 | 2.06 |

Even idle rates for the four-slot build changed from 12.65 to 1.88 between
runs. Each idle phase used a new client without opening a socket. The sign
of the overall difference reversed. These short samples cannot isolate the
app's contribution or predict daily battery drain. A longer full-client run
with controlled background activity is still needed. The temporary app was
removed after the tests.

## Regression checks

Run both configurations with loopback networking available.

```sh
cargo test --locked -p songbird-session --lib
cargo test --locked -p songbird-session --lib --features sealed-pool
```

The connection-serial and eviction tests failed with the original one-slot
implementation. The tests check key and origin separation, ambiguous scopes,
eviction order, independent idle expiry, session resumption, client isolation,
lifecycle drains and an upload interrupted by an end-of-burst event.
The TLS tests include a positive control for ordinary session resumption.
Final runs passed 174 tests with one slot and 176 with four. A separate store
lock assertion failed once during an earlier default run and passed in
isolation and on full reruns. Clippy with warnings denied passed in both
configurations. Workspace formatting and `git diff --check` passed.
