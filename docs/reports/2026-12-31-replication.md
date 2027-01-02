# Replicated mailboxes and direct WebSocket delivery

## Mailbox decision

Advance FoundationDB to a multi-host trial. In two runs of a seeded Songbird mailbox
workload, it handled bursts with much less queueing. Iggy served cached reconnects faster.
The mailbox needs per-device ordering, idempotency, ACK deletion and recovery. Letting
FoundationDB own the ordered index and its replication could remove partition leases,
standby state transfer and log reconstruction from Songbird. Device key handling, expiry
and the application retry contract still need explicit design and tests.

Keep the production backend unchanged until the trial covers a sustained hot device set,
process crashes, loss of a host, cold restarts, key recovery and deletion. Collect recipient
counts, payload sizes, ACK delays and offline durations from privacy-preserving aggregate
measurements to weight the next run. This trace is synthetic. Private group posts on
Songbird's separate group log are outside the workload.

### Primary pair

One two-minute trace per backend, Iggy first, with no competing builds. All values in
milliseconds, measured per operation or envelope. Scheduled metrics include queueing.

| Measurement | FoundationDB p50 | p99 | Iggy p50 | p99 |
| --- | ---: | ---: | ---: | ---: |
| Scheduled send to store completion | 2.867 | 188.954 | 286.057 | 2,732.613 |
| Store call | 1.748 | 187.710 | 40.869 | 993.924 |
| Scheduled send to verified online read | 3.646 | 182.183 | 326.007 | 2,913.105 |
| Scheduled reconnect to first verified envelope | 19.879 | 29.404 | 3.335 | 7.331 |
| Scheduled reconnect to last offline envelope | 19.974 | 29.518 | 3.342 | 7.361 |
| Fetch call | 0.291 | 9.106 | 0.044 | 2.271 |

Both completed 19,200 sends, 40,996 verified envelopes, 192 intentional idempotent
retries and 1,777 nonempty reconnects per run. Of the envelopes, 31,169 were scheduled
online and 9,827 offline. All sequence, replay, byte and final empty-inbox checks passed.
FoundationDB finished writes at 120.001 s and emptiness verification at 122.187 s.
Iggy finished at 122.138 s and 124.249 s. Neither needed a store retry for Unavailable.
The two FoundationDB instances recorded 17 writer retries together. Iggy reported
zero replica failures and zero log reads for fetches. Its reconnect result is entirely
cache-resident. The slowest drain took 570 ms on Iggy and 31 ms on FoundationDB.

An online device fetches and verifies actual mailbox data in this test. FoundationDB
includes chain lookup and opening the envelope after the fetch. Online status is assigned
at the scheduled send time, so a delayed send can straddle a disconnect. That happened
within a trace where Iggy's maximum online time reached 49.3 s. Offline p99 was about
92 seconds on both, mostly time waiting for the scheduled return. The WebSocket
measurement below uses a separate in-memory mailbox.

The earlier pair ran FoundationDB first with other work on the host. Online p99 was
141 ms versus 3,439 ms and reconnect drain p99 was 30.2 ms versus 6.3 ms. Iggy's
application partition ownership split 2/2 then 4/0 in the primary pair. Both instances
participated and standbys synchronized. FoundationDB data distribution was initializing
before the earlier run and healthy afterward. It was healthy before and after the
primary run. Results are reported separately because ownership and host load differed.

An excluded eight-second pilot concentrated 300 sends/s on 256 devices with up to 256
outstanding sends. FoundationDB returned Unavailable and the pilot failed. Iggy
completed with 771 ms store p99. The longer runs used lower concurrency and a wider
device population, so the pilot remains an unresolved contention risk. An interrupted
run during test setup was also excluded.

### Setup and replay

- One Ryzen 9 7950X Linux host with 30 GiB RAM and shared storage. All nodes used
  loopback. Three local processes per engine exercise real replication with logical
  failure domains. There is no independent disk, network or host failure test.
- FoundationDB 7.3.79 used triple redundancy, three coordinators, distinct machine
  and zone IDs, ssd-redwood-1, 2 GiB and a 256 MiB cache per process. Reported fault
  tolerance was zero zones for availability and one without data loss. The two
  Songbird mailbox instances each used 32 writers. The instrumented instance used
  all 32 for multi-device writes across each run.
- Iggy 0.10.0 used three VSR brokers, two shards and a 512 MiB pool per broker.
  The trial checked persisted durability and three in-sync members for every partition
  on the mailbox and idempotency topics before and after. Two Songbird instances used
  separate key directories, mutual TLS, four partitions, 64 MiB cache each and Valkey
  9.1.3 for leases. Replica counts do not establish equal crash guarantees.
- Both used two mailbox instances in one four-thread client process. Follow
  trials/fdb-mailbox/README.md in the patch. Rust 1.101.0, release, LTO disabled,
  16 codegen units. Use seed 865201, 4,096 devices, 120 seconds, 64 outstanding
  stores, 120 sends/s with 360/s for the last five seconds of every 30. The
  160/s average is offered load. These measurements do not establish peak capacity.
- Fan-out of 1, 2, 5 and 16 devices in proportions 55/30/13/2. Repeating recipient
  sets, hot devices, 256 B to 16 KiB per device. About 30% start offline and return
  in waves. Another 20% disconnect halfway and return at 90%. Cumulative ACK delays
  are 100, 300, 800 and 2,000 ms. One in 100 sends repeats its idempotency key.

## Direct WebSockets

The delivery binary selects Compio for direct routing with the default features.
A Compio worker owns the listener, socket, TLS, HTTP upgrade, Sockudo frame protocol,
heartbeats, session timers, bounded inbox and batched writes. It parses one bounded
upgrade with httparse and applies the same validation rules as the legacy endpoint.
It retains partial reads across outbound wake-ups. There is no Hyper connection or
entered Tokio runtime on this thread. The host still uses Tokio for lifecycle,
storage, policy, peer links and post-disconnect push work. The session submits owned
requests to those services. Other router modes and the Autobahn adapter retain their
existing transport. A build with --no-default-features --features private-groups
selects the previous transport for direct routing too.

### What changed throughput

Two delivery nodes, real mutual TLS between nodes, Valkey discovery, a shared memory
mailbox, authenticated Songbird clients and eight sender/recipient pairs. Each pair
has one outstanding 256-byte send. The measured interval starts before sending and
ends after the client observes both acceptance and the matching delivery. The receiver
ACKs each message with client batching set to 5 ms. The test verifies sequence,
payload, live delivery counters and eventual ACK deletion. Connections and final
cleanup are outside the throughput interval. All tables use medians of run-level
statistics. The pre-allocator experiments used the system allocator.

1. With the original scheduling, six alternating rounds of 80,000 deliveries per
   case gave Compio 84,972/s and Tokio 92,582/s over TLS. Plaintext rates were
   88,714/s and 101,622/s. All 1.92 million arrived live.
2. Giving Tokio the same cross-thread service calls in a diagnostic build mainly
   affected tail latency. In six permutations of three TLS cases, 128,000 deliveries
   each, inline Tokio reached 90,804/s at 143 µs p99. Tokio with the handoff reached
   90,735/s at 154.5 µs. Compio reached 85,774/s at 162 µs. This leaves a gap even
   with the same handoff. The test cannot attribute the remainder to any one layer.
3. On Linux, compare [Compio driver settings](https://docs.rs/compio-driver/latest/compio_driver/struct.ProactorBuilder.html)
   against the [kernel setup flags](https://man7.org/linux/man-pages/man2/io_uring_setup.2.html).
   Each worker creates its own ring and is its only submitter. Six permutations of
   80,000 TLS deliveries per mode gave default io_uring 82,320/s at 174 µs p99,
   single issuer with cooperative task work and the taskrun flag 86,609/s at
   160 µs, and single issuer with deferred task work 85,180/s at 167.5 µs.
   All workers reported IoUring. Use cooperative mode and retry default settings
   if the kernel rejects the hints. No SQ polling thread was added.
4. The largest measured improvement came from replying as soon as the store returns
   success, concurrently with peer routing. Previously the sender waited for a
   peer round trip after storage. Both paths still await the reply write and
   routing before processing the next send. A rejected store returns its rejection
   without routing. This preserves the store-before-accept rule.

| Diagnostic TLS case | Deliveries/s | p50 µs | p99 µs |
| --- | ---: | ---: | ---: |
| Tokio, previous send ordering | 89,582 | 82.5 | 151 |
| Compio polling, previous ordering | 69,791 | 109.5 | 189 |
| Compio cooperative io_uring, previous ordering | 84,924 | 89 | 162.5 |
| Compio cooperative io_uring, concurrent reply and routing | 109,196 | 68 | 137.5 |

Eight balanced rounds of 96,000 messages per case. A build overlapped the eighth
round, so the complete round was repeated in the same order. The raw file includes
both. The 28.6% within-Compio gain is a scheduling change. Both transports use it
in the following comparison.

### Allocators

Six permutations, 96,000 deliveries per transport per allocator each round, TLS.
Runtime order alternated. The integration executable now selects the same allocator
as the delivery binary. Previously the production binary selected mimalloc and the
test executable inherited the system allocator.

| Allocator | Compio/s | Tokio/s | Compio p99 µs | Tokio p99 µs | Combined peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| System | 111,388 | 112,226 | 141.5 | 123 | 98.2 |
| mimalloc | 110,485 | 112,094 | 134.5 | 126.5 | 150.5 |
| jemalloc | 114,823 | 112,070 | 122.5 | 131 | 152.1 |

Three additional rounds used 256,000 deliveries per case with rotated allocator order.

| Allocator | Compio/s | Tokio/s | Compio p99 µs | Tokio p99 µs | Combined peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| System | 110,692 | 113,602 | 132 | 122 | 301.6 |
| mimalloc | 109,758 | 111,645 | 142 | 119 | 311.0 |
| jemalloc | 115,147 | 113,224 | 118 | 122 | 346.2 |

All 8,064,000 deliveries in these two allocator series arrived live. The 1.7% rate
difference between the two jemalloc configurations is small relative to run variation.
The evidence supports calling them close on this workload. Combined peak is the median
process high-water RSS from GNU time across a pair of runs. It includes both transports
in sequence, both servers, clients, TLS, the in-memory mailbox and its retry ledger.
The allocator affects every component in that process. CPU and RSS in the CSV appear
on both rows for the process. Do not sum those fields or interpret them as per-worker
memory. The increase with longer runs makes a steady-state memory test important.

Keep mimalloc as the default. Try the jemalloc feature for a staging deployment and
compare resident memory under long-lived connections and real storage. These are
short, local, closed-loop runs with a shared memory store and no packet loss.
The production control plane and remote database wait times can change the ranking.

### Replaying the final WebSocket test

Use an isolated Valkey with credentials in SONGBIRD_TEST_VALKEY. From the repository
root, enable SONGBIRD_REQUIRE_VALKEY so a missing URL fails. Run each command once
per round, varying their order. Set WS_REVERSE=1 on alternate rounds and unset it
otherwise. Omit WS_TLS_ONLY to include plaintext. The integration test uses separate
threads for the two WebSocket workers and four workers for clients and services.

~~~sh
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
export CARGO_PROFILE_RELEASE_DEBUG=0 SONGBIRD_REQUIRE_VALKEY=1
export WS_TLS_ONLY=1 WS_PER_PAIR=32000
cargo test --locked --release -p songbird-delivery --test direct_ws -- --nocapture
cargo test --locked --release -p songbird-delivery --features system-allocator --test direct_ws -- --nocapture
cargo test --locked --release -p songbird-delivery --features jemalloc --test direct_ws -- --nocapture
~~~

The allocator features apply to the delivery binary too. Sanitizer builds and
system-allocator take precedence. No custom allocator or unsafe code was added.
