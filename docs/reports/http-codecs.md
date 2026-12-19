# Songbird HTTP response encodings, 2026-12-19

## Implementation after the benchmark

[D-0366](../DECISIONS.md) applies these results to four reads in the API
and shared Rust client. The [wire contract](../PROTOCOL.md) keeps JSON as
the default for older clients and accepts JSON from older servers.

| Response | Native preference | Reason |
|---|---|---|
| Device registry and transparency lookup | Protobuf | Compact binary fields and stable field numbers across app versions |
| Audit | Raw proof bytes | The proof is already encoded by AKD |
| Epoch roots | Concatenated 32-byte roots | The request determines the exact count and order |
| Request policy, transparency keys and GIFs | JSON | Small absolute savings for the first two, limited relative savings for cached URLs |

The raw audit and root layouts were selected from their fixed structure.
The timing tables measure the six encodings in the experiment only.
For example, the 64 KiB proof alone is 65,536 bytes by construction.

### Implementation checks

The five affected libraries passed 436 tests. All 14 live device tests
passed with isolated local SurrealDB and Valkey instances. These checks
include signed registry access, unsigned read limits, comparing compact
and JSON proofs and verifying a raw audit. Clippy passed with warnings
denied. Both changed fuzz targets compiled against a temporary copy with
an offline lockfile refresh for existing image and compression dependencies. The checked-in
fuzz lockfile was left unchanged. No fuzz campaign or mobile rollout was
part of these checks.

## What changed the most

For a 16 KiB proof lookup, changing JSON/hex to JSON/Base64 saved 33.3% of
the response body. Switching from hex to compact MessagePack or Protobuf
saved 50.0%. Postcard saved just three more bytes. A four-device list
showed a larger difference between named and positional MessagePack because
the six field names repeat for each device. The GIF fixture retained all
URL strings verbatim and saved 8.2% with positional MessagePack.

### Response body bytes

| Fixture | JSON hex | JSON Base64 | MsgPack map | MsgPack array | Protobuf | Postcard |
|---|---:|---:|---:|---:|---:|---:|
| Request policy | 19 | 19 | 15 | 10 | 10 | 9 |
| Transparency keys | 147 | 107 | 77 | 69 | 68 | 66 |
| Four devices | 1,050 | 850 | 600 | 367 | 360 | 355 |
| Lookup, 1 KiB proof | 2,370 | 1,596 | 1,193 | 1,177 | 1,176 | 1,173 |
| Lookup, 16 KiB proof | 33,090 | 22,076 | 16,553 | 16,537 | 16,537 | 16,534 |
| Audit, 64 KiB proof | 131,084 | 87,396 | 65,548 | 65,542 | 65,540 | 65,539 |
| 24 GIF results | 15,108 | 15,108 | 14,599 | 13,869 | 13,994 | 13,835 |

### HTTP/1.1 loopback, median of round p50s in µs

| Fixture | JSON hex | JSON Base64 | MsgPack map | MsgPack array | Protobuf | Postcard |
|---|---:|---:|---:|---:|---:|---:|
| Request policy | 29.8 | 31.0 | 30.4 | 30.5 | 30.3 | 29.5 |
| Transparency keys | 30.0 | 29.6 | 29.6 | 29.6 | 30.3 | 30.6 |
| Four devices | 31.3 | 30.2 | 30.0 | 29.7 | 30.0 | 29.2 |
| Lookup, 1 KiB proof | 37.8 | 31.2 | 30.6 | 30.9 | 30.8 | 29.9 |
| Lookup, 16 KiB proof | 132.4 | 48.5 | 32.5 | 31.0 | 31.2 | 31.3 |
| Audit, 64 KiB proof | 565.0 | 100.8 | 39.6 | 40.6 | 41.2 | 41.0 |
| 24 GIF results | 42.1 | 42.2 | 36.6 | 30.3 | 30.7 | 31.5 |

### Lookup with 16 KiB proof

| Codec | Encode µs | Decode µs | Encode / decode allocations | HTTP p99 µs |
|---|---:|---:|---:|---:|
| JSON hex | 45.474 | 49.537 | 8 / 20 | 239.3 |
| JSON Base64 | 9.514 | 5.812 | 7 / 3 | 110.8 |
| MsgPack map | 0.245 | 0.210 | 6 / 3 | 80.1 |
| MsgPack array | 0.223 | 0.199 | 6 / 3 | 63.6 |
| Protobuf | 0.177 | 0.452 | 1 / 6 | 70.3 |
| Postcard | 0.226 | 0.184 | 6 / 3 | 72.6 |

Protobuf used a single allocation to encode every fixture. The owned
Protobuf byte fields cost extra allocations when decoding here. Different
buffer types or reuse could change these rankings. The HTTP p50 ranges for
the 16 KiB lookup overlapped substantially across runs, from 28.3–70.8 µs
for compact MessagePack, 28.8–73.4 µs for Protobuf and 29.2–70.8 µs for
Postcard. Treat small HTTP differences and the p99 ordering cautiously.

## Method and limits

- [Standalone harness](../../bench/http-codecs/README.md), [summary CSV](http-codecs.csv)
  and [per-round estimates](http-codecs-rounds.csv). Apple M5 Pro, arm64,
  macOS 27.2.1, Darwin 27.2.0, rustc 1.99.1, release, mimalloc. Source
  checkout based on `3cb726fa` with local changes.
- Seven synthetic cases mirror six API response schemas. The two lookups
  contain 32-byte salts, 113-byte signed head fields and fixed proof lengths.
  The audit contains one opaque byte field. The device list uses four active
  devices with identity keys. URLs in the GIF page use synthetic 96-byte
  tokens rendered in hex. No production sizes or traffic mix were assumed.
- Each codec uses the same typed Rust values and decodes to owned fields.
  All 42 combinations round-tripped. JSON hex matches the field representation
  used by these APIs. Typed Serde encoding avoids the API's intermediate
  JSON value construction. The benchmark uses the hex crate to decode,
  while the app also has its own hex routines. MessagePack uses binary
  fields in both modes. Array mode and Postcard depend on field order.
  Protobuf uses explicit field numbers. The benchmark uses a single schema
  version. Separate client and server tests cover legacy JSON behavior.
- Criterion measured 30 samples per operation, 40 ms warmup, 140 ms target,
  four rounds reversing and rotating codec order. The summary uses the median
  of per-round median estimates. Input fixtures were reused, with new output
  objects on each iteration. A separate test measured 100 iterations per
  operation with Songbird's counting system allocator. Reallocations count
  as allocations. Requested bytes are cumulative, not live memory.
- Hyper 1.12 client and server on separate Tokio threads, single outstanding
  request per persistent TCP connection, TCP_NODELAY. Each codec occupied
  each order position twice over 12 rounds. Each trial warmed up 100 requests
  and timed 1,000. The client timed request submission through response
  decoding, checking every result. The tables report medians of round
  percentiles. Body bytes exclude HTTP headers. The loopback server encodes
  each response anew, including GIF results that a real service could cache.
- This isolates HTTP response handling. There is no TLS, compression, mobile
  network, concurrent load, production routing, signing, proof validation or
  datastore work. Request bodies were held constant. The results cannot
  predict total API latency or real-world bandwidth savings without endpoint
  frequencies, actual sizes, cache hit rates and device measurements.
