# Songbird PR 9 · Mailbox and delivery evaluation

**Recommendation.** Continue with FoundationDB for the next mailbox trial. Keep SurrealDB for the registry. Keep the existing Iggy deployment running until recovery and client compatibility are proven. In this application the mailbox is a mutable ordered inbox. The hard requirements are atomic per-device sequence allocation, idempotent multi-recipient writes, ordered resume, cumulative ACKs, deletion and recovery. Replicating an append-only stream covers only part of those requirements.

## One database process, one mailbox instance

Two 60-second runs each, in SurrealDB, FoundationDB, FoundationDB, SurrealDB order. Each cell gives the range across runs in milliseconds. These are measurements of Songbird's adapters and the workload includes queueing. The client verifies actual mailbox reads. A sender's acceptance and a recipient seeing a message are different events.

| Measurement | FoundationDB p50 | SurrealDB p50 | FoundationDB p99 | SurrealDB p99 |
|---|---:|---:|---:|---:|
| Scheduled send to durable write | 2.30–2.31 | 4.52–4.55 | 3.97–4.07 | 10.44–11.12 |
| Store call | 1.23–1.24 | 3.35–3.45 | 2.90–2.93 | 9.43–10.14 |
| Scheduled send to verified online read | 2.91 | 5.39–5.45 | 5.39–5.55 | 11.90–12.29 |
| Scheduled reconnect to last waiting envelope | 11.98–12.24 | 8.83–10.00 | 16.86–19.43 | 19.61–22.62 |
| Fetch call | 0.24 | 0.62–0.64 | 5.86–5.89 | 14.15–14.32 |

At this offered load both kept up. FoundationDB cut online p99 by about 55%. SurrealDB was faster on the median reconnect. At the tail FoundationDB finished drains sooner. For both, offline p99 was about 46 seconds, mostly scheduled time disconnected. These runs measure latency at 160 sends/s on average. They do not measure maximum sustained throughput.

Every run verified 9,600 sends, 20,379 envelopes, 96 idempotent replays, 15,927 online and 4,452 offline envelopes, and 1,360 nonempty reconnects. All four passed sequence, payload and empty-inbox checks. Both finished final verification around 62.2 seconds. No application retries for Unavailable. The original SurrealDB writer recorded 31 and 32 retries across its internal batches. FoundationDB recorded zero.

### What changes with concurrent writers

The original SurrealDB adapter failed twice at send 200 with Unavailable after retries when two mailbox instances shared a database. The source collected the expected counters without checking them in the transaction. An unacknowledged row can cause a duplicate-key error, and deleting it can allow a stale sequence to be reused. A regression test must cover both halves of this problem. This finding applies to Songbird's adapter. It does not establish a general SurrealDB limitation.

### Workload and fairness

- Same single Linux host, loopback and shared storage. FoundationDB 7.3.79 single, SSD Redwood. SurrealDB 4.0.1, SurrealKV with sync=every. The latter is a single server. There is no replicated SurrealDB figure here.
- Four-thread Tokio generator and Tokio mailbox baseline, system allocator, release builds with LTO off and 16 codegen units. FoundationDB uses 32 transaction writers and its C network thread. SurrealDB uses one batching writer per instance. Original adapter timings above predate the counter guard and timer changes.
- Seed 865201, 4,096 devices, 64 outstanding stores, 120 sends/s with 360/s for the last five seconds of every 30. Fanout of 1, 2, 5 or 16 with probabilities 55%, 30%, 13% and 2%. Payload sizes 256 B to 16 KiB per device. Repeated recipients and a hot subset. About 30% start offline and return in waves. Another 20% disconnect midway and return near the end. ACK delays of 100, 300, 800 and 2,000 ms.
- The trial provisions FoundationDB device keys before timing and includes opening stored envelopes after reads. SurrealDB stores the supplied client ciphertext directly. Neither workload models the entire mobile app, private group history, cellular networks, real user distributions or an independent host failure.

## Correctness before throughput

The regression test stores sequences 1 and 2 through different writers, ACKs through 2, waits for deletion, and submits a two-device send via the stale first writer. Without the guard the result was [2, 1]. With the guard the result was [3, 1] and the first device could fetch the new envelope after cursor 2. Device-counter pairs are compared inside the transaction, including expected absence on first insert. A mismatch reloads the counters and retries the whole batch.

After adding this guard the SurrealDB suite passed. A separate two-writer Tokio smoke run then found an empty read where a row was expected. The classifier could interpret a response containing only skipped statements as success. The patch also treats empty and otherwise unclassified failed transaction responses as retryable. The nine-second recheck passed, including 1,080 sends and 2,270 entries. The exact cause of the earlier mixed failure remains unconfirmed. Keep testing commit failures, overlapping ACKs, deletion and capacity with multiple instances before relying on this adapter.

## Two independent writers on Compio

Each row uses the same 60-second trace and one database process. The Compio writer handles persistent work. The load generator and mixed read tasks use Tokio. These are mailbox timings, distinct from the direct WebSocket tests below. The corrected SurrealDB adapter is used here. Both arms include any retry delays. Latencies are in milliseconds.

| Run | Scheduled store p99 | Online p50 | Online p95 | Online p99 | Online max | Reconnect drain p99 | Writer retries |
|---|---:|---:|---:|---:|---:|---:|---:|
| SurrealDB first | 15.70 | 7.60 | 13.05 | 18.58 | 330.89 | 14.41 | 3,868 |
| FoundationDB second | 203.55 | 3.07 | 5.29 | 184.85 | 439.96 | 19.67 | 9 |
| FoundationDB first | 7.89 | 3.13 | 5.06 | 8.53 | 357.18 | 23.46 | 2 |
| SurrealDB second | 16.31 | 7.38 | 12.87 | 18.25 | 24012.83 | 14.23 | 3,851 |

FoundationDB consistently had lower typical latency. Its tail was volatile. The first pair's FoundationDB process logged six TLogQueueCommitSlow events during the run, the second logged two. These correlate with slow writes and do not identify their underlying cause. The reversed pair followed a database restart. Data distribution was still initializing at the pre-run status check and healthy during the FoundationDB run. No timed mixed run competed with a build. Other local activity including repository writes shared the disk. Measure transaction-log sync times, disk queue depth, per-writer waiting time and application percentiles together on independent hosts. Do not select a runtime or size a production deployment from the best run.

Internal retries count different work in the two adapters. A SurrealDB retry can repeat an entire batch after a stale counter or resolve an existing idempotency record. A FoundationDB writer counts transaction retries. Neither count is a count of lost messages. The client-visible error budget, cumulative ACK progress and exact payload checks are more useful acceptance criteria.

Each run passed all 20,379 envelope checks with zero application retries. One online observation in the second SurrealDB run took 24.013 seconds. Classification uses the scheduled send time, so a delayed send crossing a disconnect can wait through the device's 24-second offline window. This is consistent with the outlier, though the aggregate data do not prove the cause. The longest store call in that run was 529 ms.

## Replication and earlier Iggy results

With two mailbox instances and triple FoundationDB, the 60-second Compio writer run had p99 scheduled store of 7.73 ms, verified online read of 9.97 ms and full reconnect of 20.65 ms. Both instances together recorded two writer retries. The one-replica Tokio run with two instances had 4.41, 5.79 and 22.43 ms respectively. The runtime and replica count both change, so this comparison cannot isolate replication overhead.

The earlier 256-device hot-set failure did not recur in the two new eight-second triple FoundationDB Compio runs. Both completed 2,400 sends and 5,306 envelopes at 300 sends/s. Verified online p99 was 6.66 ms at a cap of 64 outstanding stores and 7.36 ms at 256. A higher cap does not mean that many writes were simultaneously active. This short recheck does not establish a saturation limit.

In the earlier 120-second replicated Iggy trial, scheduled store p99 was 2,733 ms on Iggy against 189 ms on FoundationDB. Iggy's reconnect p99 was 7.36 ms against 29.52 ms on FoundationDB with Iggy's fetches served from cache. That pair used 19,200 sends and 40,996 envelopes per backend. Compare within that pair. The longer offline intervals, adapter versions, cache state and replica arrangements differ from the new comparison.

All replicas ran on one machine. FoundationDB used three logical zones and three coordinators for triple redundancy. Status showed healthy replication during and after testing, zero zones of availability tolerance and one without data loss. An earlier startup status showed initializing data distribution and trace file warnings until the temporary log directory was created. Replica count and successful local reads provide no evidence that losing a physical host is safe.

## WebSocket delivery with jemalloc

Each arm runs eight persistent cross-node sender and recipient pairs on loopback with TLS on client sockets, mutual TLS between nodes and Valkey discovery. Each pair has one outstanding 256-byte send. The measured latency spans sending through acceptance and recipient delivery. Every pair checks increasing sequences and exact bytes. Final ACK drain is verified outside timing. All measured deliveries arrived live. The FoundationDB fixture pre-provisions device keys and sends the original client ciphertext on the live link. It does not test the shipping client's offline decryption.

These are medians of per-run values, with runtime order alternated. Compare the two runtime columns within the same row. The three stores have different durability, work and test lengths.

| Workload per runtime | Compio deliveries/s | Tokio deliveries/s | Compio p50 / p99 | Tokio p50 / p99 |
|---|---:|---:|---:|---:|
| Shared memory, 4 × 256,000 | 111,236 | 112,556 | 67.5 / 124.5 µs | 66.5 / 130 µs |
| Triple FoundationDB, 4 × 12,000 | 2,498 | 2,284 | 1.90 / 3.82 ms | 1.94 / 4.26 ms |
| Single SurrealDB, 2 × 4,000 | 1,749 | 1,884 | 4.52 / 5.71 ms | 4.16 / 5.48 ms |

With the memory mailbox Compio was 1.2% behind Tokio on throughput. With triple FoundationDB, the median favored Compio by 9.4% but the individual runs varied substantially. An earlier series of four paired runs before bounding the ACK queue measured 2,439 versus 2,481 deliveries/s. Treat these as comparable on this host. With SurrealDB, Tokio led by 7.7% in two short runs. There is no consistent winner across all storage configurations.

The native trial removes the old per-operation session dispatch to Tokio. Compio owns WebSocket I/O, peer transport, mailbox writer scheduling and ACK work. The peers still exchange framed requests through bounded queues and FoundationDB still uses its C client network thread. Some synchronization primitives come from tokio::sync and do not enter a Tokio runtime. Valkey membership refresh uses a blocking worker outside the send path. The full service host, optional background tasks, request gate, client/load generator and Iggy SDK still use Tokio. Deployments requiring Iggy run their delivery path on Tokio. Native development routing uses a shared SurrealDB mailbox without the request gate. The FoundationDB delivery comparison is a separate trial.

## Verification

The 17 FoundationDB contract tests passed. The ten SurrealDB tests passed under both Tokio and Compio. Eleven live direct routing tests passed on each implementation, including takeover, network partitions, device closure and restoration. Eight Valkey tests passed. The default delivery and router unit suites passed 20 and 11 tests respectively. The fallback delivery build passed 17. These counts overlap between builds. The complete app simulator, mobile clients and production failure drills were outside this test run.

For reproduction see `trials/fdb-mailbox/README.md`. The two-writer rows labelled first and second are in chronological order. The raw result names use `final-multi` and `reverse-multi` for those pairs, `paired` for the one-instance and original two-instance runs, `triple` for replicated mailbox traffic and `final-memory`, `final-fdb` and `final-surreal` for the jemalloc socket tests. The older socket series uses `native-fdb`.
