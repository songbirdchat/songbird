# Where the shared mailbox stalls occurred

31 December 2026 · PR #9 · FoundationDB 7.3.79 · baseline d3cd384

**Decision.** Keep shared ciphertext for eligible fanouts, keep the full replicated
commit before accepting a send, and test the EIO direct I/O profile on staging.
The largest improvement came from the database file path. The smaller writer
improvement also works without changing the server configuration. Songbird
does not set FoundationDB server knobs. This PR changes no fleet settings.

## 128 recipients per send

The [initial comparison](2026-12-31-presence.md) interleaved two layouts and
measured 64 sends of each size. Its nearest-rank p99 was the maximum, and a
larger separate write could affect the next shared send. This time the shared
test runs independently, including immediately after a complete database restart.

Each number below is a **per-run p99 in milliseconds**. The store call covers
tagging, queueing, reads, locking, encryption and waiting for replicated commit.
Commit is the interval spent awaiting `trx.commit()`. Each isolated sequential
run sent 2,048 shared 4 KiB bodies. The numbers within a row follow run order.

| Server profile | Writer | Runs | Store p99 | Commit p99 | Commits ≥100 ms |
| --- | --- | --- | ---: | ---: | ---: |
| Stock Linux KAIO | Original | k0, k1 | 403.49, 366.72 | 401.95, 364.85 | 680, 283 |
| EIO direct, default batching | Original | s1, s2 | 17.46, 15.92 | 12.85, 11.55 | 0, 0 |
| EIO direct, default batching | Updated | s0, s3 | 15.39, 12.47 | 10.23, 9.66 | 0, 0 |
| EIO direct, shorter batching | Original | d0, d3 | 23.53, 22.24 | 15.50, 15.59 | 0, 0 |
| EIO direct, shorter batching | Updated | d1, d2 | 16.94, 15.82 | 12.02, 10.84 | 0, 0 |
| EIO direct, 16 workers | Original | w1, w2 | 16.04, 15.58 | 11.65, 10.65 | 0, 0 |
| EIO direct, 16 workers | Updated | w0, w3 | 15.05, 14.93 | 9.86, 10.21 | 0, 0 |

### Restart control with the same updated binary

After testing the alternate settings, I restored stock KAIO, ran r0, restarted
all three servers with just the two EIO direct flags, and ran r1. The first 512
sends used identical settings and the same release binary. The replication
check passed before and after each run. Both backends use direct I/O here.

| Run | Store p50 | Store p95 | Store p99 | Max store | Commit p99 | Stores ≥100 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| r0 stock | 52.16 | 265.16 | 347.02 | 495.52 | 345.52 | 236 / 512 |
| r1 EIO direct | 3.40 | 3.80 | 4.05 | 4.96 | 2.57 | 0 / 512 |
| r2 EIO direct continued | 3.42 | 5.66 | 14.91 | 21.62 | 10.73 | 0 / 2,048 |

All times are milliseconds. All 236 slow commits in r0 overlapped journal
waits. For sizing, the **12.47–15.39 ms** range from s0, s3 and r2 is a better
description of sequential p99 with this profile than the first 512 samples.
The repeated long tests still share a host and are not independent samples
of production conditions.

The default-batching run order was updated, original, original, updated. With
eight concurrent sends targeting the **same 128 devices**, caller p99 was
38.30 and 38.28 ms with the updated writer versus 48.69 and 44.18 ms with the
original. Throughput was 292–300 versus 279–281 sends/s. Each case stored 1,024
messages in 256 transactions. Queueing still matters. Shorter batching reversed
the p99 advantage under concurrency (49–53 ms updated versus 43–50 ms original).
Extra workers did not consistently improve the default. Keep the simpler profile.

Repeating the original paired comparison three times on EIO direct with default
batching gave a median 4 KiB shared-store p50 of **4.97 ms** and p95 of **10.32 ms**.
The earlier measurements were 75.44 and 325.42 ms. The shared body still used
39,640 logical bytes per send versus 543,674 separately. The time comparison
spans different restarts. Do not attribute the full difference to Rust code.

## Evidence and limits

- In k0 and k1, 996 of 4,096 writer samples crossed 100 ms. Of those,
  **963** crossed 100 ms in the commit phase alone. All 963 commit intervals
  contained a sample of at least one local FDB server thread waiting in
  `jbd2_log_wait_commit`. There were no retries. Queue p99 was 36 µs in both
  runs. Preparation p99 stayed below 7 ms. The earlier paired p0 run showed a
  499.47 ms commit and a 497.98 ms maximum server file sync in an overlapping
  30-second metrics window.
- The wait-channel sampler read the three local test processes every 25 ms.
  This identifies concurrent [ext4 journal waits](https://docs.kernel.org/filesystems/ext4/journal.html).
  It cannot identify a transaction by ID or isolate the disk, kernel, controller
  or firmware as the sole cause. The unmodified server sometimes ran fast too.
  After the two slow runs, the 64 shared 4 KiB sends in k2 peaked at 12.31 ms.
- The [disk queue recovery path](https://github.com/apple/foundationdb/blob/7.3.79/fdbserver/DiskQueue.actor.cpp#L822-L835)
  zeros unused log space. [KAIO](https://github.com/apple/foundationdb/blob/7.3.79/fdbrpc/include/fdbrpc/AsyncFileKAIO.actor.h#L276-L288)
  can use a zero-range allocation. [The default file implementation](https://github.com/apple/foundationdb/blob/7.3.79/flow/IAsyncFile.actor.cpp#L34-L52)
  writes zeros. The lab showed unwritten log extents during the slow KAIO runs
  and none on the six log files inspected after EIO direct recovery. Switching back to KAIO reproduced unwritten
  extents on four of six log files in r0. All six were fully written when
  checked during r2.
  This is a plausible filesystem mechanism. More data is needed to separate
  it from changing disk load and log reuse.
- Buffered EIO alone still had a 244.62 ms store p99 in e1. A separate disposable
  KAIO experiment with shorter batching failed its readiness test. Of 512
  canary writes, 28 exceeded 20 ms and the maximum was 654 ms. It never reached
  128 consecutive fast small writes. No bulk warmup was used for the EIO direct
  comparisons. All retained profiles wait for durable writes. The
  [backend selection](https://github.com/apple/foundationdb/blob/7.3.79/fdbrpc/Net2FileSystem.cpp#L68-L80)
  and [EIO sync implementation](https://github.com/apple/foundationdb/blob/7.3.79/fdbrpc/include/fdbrpc/AsyncFileEIO.actor.h#L395-L425)
  are version-specific.
- All runs used three processes with distinct logical zones, triple replication,
  three coordinators, Redwood SSD storage and ssd-2 logs on **one ext4 NVMe volume**.
  Each process had a 2 GiB limit and 256 MiB cache. Tests waited for healthy
  replication. The same cluster was reused, with different disk and log histories.
  This is a single-host diagnostic. It cannot establish independent failure
  tolerance, production p99 or cross-host network latency.

## Changes in Songbird

One in-memory counter state per device tracks pending messages and the last
shared sequence. The writer reuses the sorted recipient order, checks capacity
for duplicates together, and writes the final counter, new chain start and
hourly indexes at most once per device per transaction. Shared stamp parsing
runs once. Each device still gets its own locked key and cleanup reference.
The commit marker, conflict reads, replay handling, expiry and ACK protocol stay
in place. A new [commit histogram](../RUNBOOKS/delivery.md#investigating-slow-mailbox-commits)
measures successful transactions with new mail without recipient or message labels.

The 75 mailbox, router, send and delivery unit tests passed. On EIO direct,
18 live mailbox tests, five envelope protection tests and two direct WebSocket
tests passed. The paired test opens offline messages, acknowledges 127 devices,
checks the remaining copy, forgets the final device and checks for orphan rows.

## Reproduction and rollout

Use the [Compio harness](../../trials/fdb-mailbox/README.md#replicated-shared-body-latency)
and [per-run CSV](2026-12-31-shared-commits.csv). The benchmark uses jemalloc
and the native client with no Tokio runtime. One enrollment per device and one
initial chain-establishing send precede timing. There is no client WebSocket,
HTTP or WAN hop. The closed-loop workload issues the next request when a slot
opens. It does not measure a fixed arrival rate. The phase rows cover writer
attempts, while caller percentiles include every send. Earlier diagnostics
used repeated-byte bodies and later comparisons encoded the send index in the
first eight bytes for concurrent verification. Both encrypt before storing.

1. For the original build apply just the trial harness change to d3cd384.
   For each profile restart all three lab processes with existing data. Verify
   the release, roles, engine, replication health and startup arguments in the
   server traces. Repeat in reverse build order. Keep the first run.
2. Use default server options for KAIO. Add both flags below to each **test**
   server for EIO direct. The first flag alone selects the buffered control.
   These settings affect FoundationDB file I/O only. Songbird keeps Compio.
3. For the worker experiment also set `--knob_eio_max_parallelism 16`.
   The shorter-batch experiment used the six extra flags in the second block
   instead. Neither experiment justifies changing production defaults.

```sh
--knob_disable_posix_kernel_aio 1 --knob_eio_use_odirect 1
```

```sh
--knob_commit_transaction_batch_interval_from_idle 0.0001 \
--knob_commit_transaction_batch_interval_min 0.0001 \
--knob_commit_transaction_batch_interval_max 0.001 \
--knob_start_transaction_batch_interval_max 0.00025 \
--knob_storage_commit_interval 0.1 --knob_storage_commit_bytes 2000000
```

Follow FoundationDB's [latency guidance](https://apple.github.io/foundationdb/performance.html#latency)
and [transaction limits](https://apple.github.io/foundationdb/known-limitations.html).
Keep independent reads parallel and mutations bounded. Test
[dedicated log volumes](https://forums.foundationdb.org/t/warning-a-single-process-is-both-a-transaction-log-and-a-storage-server/1580)
on separate physical hosts, with real TLS, sustained mixed traffic, log growth,
restarts and failover before promoting a new storage profile. To roll back a
staging profile remove its flags and restart using the cluster's maintenance
procedure. Never edit log files or disable sync to improve a benchmark.
