# Local measurements, 23 December 2026

Apple Silicon, macOS, Rust release profile, JDK 21, Photon 1.3.0, loopback only. These are exploratory observations, not a capacity target. The test corpus is intentionally repetitive. It lacks real geographic diversity, full addresses, real devices, network cost and a cold-cache trial.

## Matched input

Generate 100,000 numbered cafes and ten cities using the README recipe. In a separate directory use the pinned JAR from the private deployment Dockerfile. Pass the same JSONL to both programs. Start the Rust server as in the README. Use separate terminals for the Java server and driver.

```sh
mkdir -p target/reference
java -XX:ActiveProcessorCount=2 -Xms256m -Xmx1g -jar "$PHOTON_JAR" import -data-dir target/reference -j 2 -languages en,de,fr -import-file target/test.jsonl
java -XX:ActiveProcessorCount=2 -Xms256m -Xmx1g -jar "$PHOTON_JAR" serve -data-dir target/reference -listen-ip 127.0.0.1 -listen-port 24324 -j 2
python3 -B bench/compare.py --java-port 24324 --rust-port 24325 --workers 2 --requests 1440 --warmup 24
```

| Measurement | Java | Rust |
|---|---:|---:|
| CLI import including startup, wall seconds | 7.39 | 0.77 |
| Maximum RSS in bytes during import | 1,003,126,784 | 110,133,248 |
| Index disk usage in KiB | 13,148 | 9,908 |
| HTTP p50 / p95 / p99 in ms | 3.151 / 10.543 / 16.405 | 0.103 / 2.765 / 5.021 |
| Successful HTTP responses per second | 456 | 4,060 |
| Timed request failures | 0 / 1,440 | 0 / 1,440 |

One run per implementation. The Java CLI includes OpenSearch startup. The Rust internal import timer measured 0.501 seconds including index publication. The two-worker setting configures search concurrency, not a CPU affinity limit. Each worker warms up for 24 calls. Timings use successful responses only. Use `/usr/bin/time -l` on macOS to collect peak RSS separately from allocation instrumentation.

**Parity gate remains open.** All 40 statuses matched. Of 36 successful comparisons, 29 result orders matched and 27 of 31 nonempty unions had the same first result. Broad, numeric, reordered, biased, bounding-box, tag and category queries differed. One invalid request returned a different diagnostic. Rust adds Cache-Control for privacy. Run with `--strict` to fail on any header or JSON discrepancy. Do not ignore these differences to declare equivalence.

## Allocation accounting

```sh
cargo run --release --locked --example allocations
cargo build --release --locked --example import_alloc
target/release/examples/import_alloc target/test.jsonl
cargo test --release --locked --lib index::tests::profile -- --ignored --nocapture
```

The global counting allocator runs only in examples. For the 100,010-place import including commit and writer shutdown with one 32 MiB writer, each document averaged 58.81 allocations, 12.32 reallocations and 5,510 cumulative allocated bytes. The counter adds overhead. Its elapsed time is unsuitable for throughput comparisons.

On the separate 5,000-place warm microbenchmark, 200 iterations per case, these numbers cover query parsing, index lookup, reranking and streamed response generation. They exclude sockets and HTTP framing.

| Case | Allocations | Reallocations | Cumulative bytes |
|---|---:|---:|---:|
| Autocomplete | 284 | 2 | 61,730 |
| Exact | 45 | 9 | 20,438 |
| Typo | 301 | 3 | 63,923 |
| Reverse | 198 | 7 | 48,872 |
| Miss | 43 | 2 | 3,901 |

The previous 4 KiB JSON store requested 123,130 bytes per full autocomplete. A dictionary-backed bytes column reduced the number of allocations but increased warm index p50 to 67 µs. A direct decoder over 1 KiB MessagePack blocks reached 42 µs p50 and 57 µs p95 with lower cumulative bytes. The initial text and spatial planning and matching are still performance-sensitive, especially for dense or popular prefixes. These counters do not imply zero allocations.

## Repeated comparison after address and ranking changes

The places_v4 candidate was built with the same commands and the 100,010-row fixture above. Both servers were already warm. Each of three further loopback trials ran 1,440 requests per implementation using two workers with 24 warmups per worker. Other mobile builds were running on the Mac. These are medians of the three per-run measurements. They include HTTP handling and the local driver.

| Measurement | Java | Rust |
|---|---:|---:|
| p50 / p95 / p99 in ms | 1.579 / 6.694 / 14.231 | 0.114 / 2.757 / 4.926 |
| p99 range in ms | 13.937–15.270 | 4.887–4.935 |
| Successful responses per second | 772 | 4,022 |
| Failed requests | 0 / 4,320 | 0 / 4,320 |

The new release import took 0.53 s wall time in one run with two workers and 128 MiB configured writer memory, 110,395,392 bytes peak RSS and 9,916 KiB on disk. A separate one-worker counting run measured 58.81 allocations, 12.32 reallocations and 5,510 cumulative bytes per imported row. The 5,000-place warm counter measured 200 iterations per streamed response case.

| Case | Allocations | Reallocations | Cumulative bytes |
|---|---:|---:|---:|
| Autocomplete | 283 | 1 | 61,602 |
| Exact | 39 | 7 | 27,882 |
| Typo | 297 | 2 | 63,775 |
| Reverse | 198 | 6 | 48,792 |
| Miss | 41 | 2 | 3,893 |

Exact case bytes vary with the index segment layout and increased relative to the original report. Remeasuring the frozen pre-change executable in this session gave 47 allocations, 11 reallocations and 27,942 bytes. A smaller initial postings reserve gave no measurable improvement and was discarded.

The 40-case replay matched 40 statuses, 32 JSON bodies and 29 of 31 first results. Eight responses differed. The [380-request probe](../tests/photon_http_probe.py) matched 378 statuses, all content types and 364 decoded bodies. All Rust responses disabled caching. See [relevance](RELEVANCE.md) for a separate, labeled 158-case evaluation. Java remains the reference and the production-size comparison is outstanding.

## Streaming geographic terms

Compared with the frozen Rust binary from `02e432ad`. The updated writer reuses a term buffer for every grid scale. A reverse lookup or bounding box now walks the wrapped rectangle directly. There is one 16-byte reusable string per spatial clause per segment, replacing the list of separate strings. Existing places_v4 indexes work without rebuilding.

Six pairs of imports on the same Mac, alternating execution order, used the same 100,010-row fixture, two threads, 128 MiB writer and fresh directories. The table shows medians. Wall time includes process startup. A preliminary run with unavailable RSS counters was excluded before the paired run.

| Measure | Earlier Rust | Updated Rust |
|---|---:|---:|
| CLI wall time in seconds | 0.510 | 0.485 |
| Internal import in seconds | 0.508 | 0.487 |
| Maximum RSS in bytes | 110,747,648 | 110,649,344 |
| Allocations per row | 58.81 | 55.81 |
| Reallocations per row | 12.32 | 9.32 |
| Cumulative allocated bytes per row | 5,509.81 | 5,461.72 |
| Warm reverse allocations / reallocations | 198 / 6 | 194 / 2 |
| Warm miss allocations / reallocations | 41 / 2 | 40 / 2 |

Counters were collected separately with the examples above. The other three warm allocation counts were unchanged. Across three loopback trials with two workers, 24 warmups per worker and 1,440 requests each, both binaries returned identical responses on all 40 strict cases using the same previous-format index. Median HTTP p50 / p95 / p99 in milliseconds went from 0.105 / 2.804 / 5.247 to 0.107 / 2.799 / 5.190, and throughput from 3,956 to 3,934 requests per second with no errors. Treat request timing as unchanged. Import wall time varied from 0.48 to 0.71 seconds before and 0.47 to 0.75 seconds after.

Rebuilding the 5,181-place relevance fixture and comparing against Photon 1.3.0 again gave 155/158 first-result judgments for Rust, 144/158 for Java, and 114 equal JSON responses. Java returned HTTP 400 for the structured Czech house number `100/9`. Rust returned the expected address. The strict Java comparison remains open.

### HTTP contract after hexadecimal coordinate support

On the same 100,010-place fixture, three fresh Java and Rust process pairs each matched all 380 statuses and Content-Types. All 380 Rust responses carried no-store. Decoded body matches were 367, 318 and 318. The probe now counts differences confined to parameter order inside error messages alongside the raw mismatches. It found 0, 49 and 49 respectively. Java changes parameter ordering between starts. Strict mode still fails on any difference.

The 13 consistent mismatches were nine reverse error diagnostics (missing coordinates and invalid radii), debug output, two search results (category-only and house-number-only) and status metadata. Rust returns validation messages instead of Java null dereference or OpenSearch exception text. The status check alone does not establish parity.

A separate local differential check compared the raw binary64 bits or rejection for 60,000 generated decimal-exponent hex literals and mutations with Java 21 Double.parseDouble. No differences were observed. Unit tests cover rounding ties, subnormals, large exponents, malformed input, coordinate bounds and bounding boxes.

### Cancellation and location bias

Six paired release runs against a7171eba on the same 100,010-place index used bench/compare.py timing with two persistent clients, 48 warmup requests per client and 4,320 measured requests per run. Each process pair ran in both orders. Three separate runs per engine compared the revision to the pinned Java JAR with the same driver settings. Rows show medians, with zero unsuccessful timed requests.

| Pair | Implementation | Requests/s | p50 ms | p95 ms | p99 ms |
|---|---|---:|---:|---:|---:|
| Rust builds | a7171eba | 4,316 | 0.111 | 2.834 | 4.658 |
| Rust builds | revised | 7,639 | 0.105 | 1.007 | 1.390 |
| Java reference | Photon 1.3.0 | 698 | 1.824 | 7.457 | 14.750 |
| Java reference | revised Rust | 7,990 | 0.096 | 1.017 | 1.400 |

The first cancellation-only prototype was slower, at 3,888 versus 4,459 requests/s. The revision includes direct traversal of up to three postings per term and a conservative score bound. Once the candidate heap fills, latitude alone can rule out a place even at its best possible longitude. Retain all ties and use the exact scoring function for remaining candidates. Latitude spread in this synthetic dataset is favorable. On real addresses with similar latitudes the bound may skip very little. These measurements do not predict production performance.

The 380-case HTTP probe matched the earlier Rust build in full. All 40 replay cases and 1,200 additional seeded location, zoom, limit and bias variations matched its statuses, selected headers and raw bodies. The 158-case Java relevance comparison retained the prior scores. The Java HTTP probe still had 13 consistent differences plus 49 parameter ordering differences on this JVM start.

A cancelled request no longer needs to exhaust its candidate budget. The worker checks between segments, words, blocks of 256 posting iterations and stored documents. The cancellation signal costs one small Arc allocation per admitted HTTP request, outside the in-process allocations example. In the 5,000-place example the exact streamed query dropped from 39 allocations to 36 and from 27,882 to 27,690 cumulative bytes. The other four streamed workloads had unchanged counts.
