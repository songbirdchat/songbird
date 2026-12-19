# Songbird gateway experiment on Linux

Implement and run a reproducible comparison of Tokio work stealing, Tokio
thread-per-core and Compio thread-per-core for Songbird's WebSocket delivery
service. Optimize the gateway, verify correctness under failure, and tell me
which design you would ship and why. Treat every runtime as a credible winner.
Deliver working code, tests, a repeatable harness, raw measurements and a
decision report. Continue past the plan and the first successful benchmark.

## 1. Establish the starting point

Read AGENTS.md, docs/prompts/00-constitution.md, docs/DECISIONS.md,
docs/PROTOCOL.md and the relevant threat model and realtime prompts.
Review D-0032, D-0043, D-0360 and D-0364 where present. Inspect
services/delivery, crates/runtime, crates/router, crates/mailbox,
crates/compio-clients, songbird-loadgen, bench/m3/transport.py, bench/m7,
bench/directory, bench/runtime-echo and the reports P02-M3, P02-M7,
native-compio and compio-clients. Verify APIs against the pinned sources.

Record HEAD, dirty state, toolchain, lockfile and relevant source hashes.
Some Compio work may exist only on the original Mac. Check for the
compio-ws and compio-uring features, completion.rs, the transport harness
and native clients. Identify missing pieces explicitly. Reuse what's present.
If the checkout lacks prior experiments, implement the necessary equivalents
locally and distinguish them from the original work. Never discard local edits.

Keep all changes experimental and opt-in. Preserve the existing per-core
Tokio production default, API services and wire protocol. Use Redis/Valkey
for inter-node notifications. No direct TCP mesh. Use bounded Crossfire for
new application channels, including replies where applicable. Preserve
existing channels in the unchanged baseline and identify runtime-internal
channels separately. No dependency trust changes, audit exemptions, relaxed
sandboxing, deployment, pushes or PRs. Record unresolved gates honestly.

Use synthetic accounts, fresh local credentials, disposable data and dedicated
loopback or isolated test endpoints. Inspect existing scripts before running
them, especially environment loading, cleanup and volume deletion. Never
touch a shared stack, production credentials or real user traffic. Keep
secrets, content, identifiers and addresses out of logs and result files.
Clean up only resources created by this experiment.

## 2. Make the comparisons fair

Build separate release binaries from the same source snapshot. Give each
a unique output path and manifest. Verify the actual runtime, I/O driver,
worker count, CPU affinity, backend and allocator at startup. Make an
incorrect combination fail before collecting results.

| ID | Gateway | Required implementation |
|---|---|---|
| A | Tokio multithread | One runtime with N worker threads, normal work stealing and migratable connection tasks |
| B | Tokio thread-per-core | N pinned OS threads, each with a current-thread runtime and local connection tasks |
| C | Compio polling | N pinned OS threads, native Compio sockets and polling driver |
| D | Compio io_uring | Same as C with verified io_uring, initially without provided buffers |
| E | Compio io_uring managed reads | Same as D with provided buffers enabled and verified on the measured TLS receive path |

Retain an untouched delivery build as a regression reference. Verify whether
it already matches B. Do not equate one worker with a multithread runtime.
For A, keep normal scheduling inside the same N-core cpuset. For B–E pin
one worker to each of those physical cores. Use one listener per worker
with SO_REUSEPORT where feasible. Also give A a conventional shared-listener
trial. Record accept distribution, task migration and listener differences.
Do not force A into a thread-local design that prevents work stealing.

Run two distinct comparisons.

1. **Matched implementation.** Share as much protocol, socket policy, TLS,
   buffering, directory, queue, batching, backpressure, authentication and
   storage code as possible. Use the same backend clients and storage CPU
   budget. Label unavoidable differences. Compare A/B/C/D before optimizing.
2. **Best validated implementation per runtime.** Give each variant the same
   tuning budget and workloads. Allow idiomatic scheduling and buffer reuse.
   Include E here. Freeze tuning before testing separate holdout seeds.
   Measure each change independently against its parent. Label combined
   runtime, routing and client changes as whole-system comparisons.

Use the same sockudo-ws protocol behavior, rustls TLS 1.3 settings, ticket
policy, frame limits, compression policy, TCP_NODELAY, backlog, flush deadlines,
release flags, compiler, allocator, storage durability and rate limits across
matched trials. Use mimalloc first. Compare glibc and optionally jemalloc in a
separate paired experiment on finalists. Keep allocator choice independent of
runtime choice. Account for all storage, helper, blocking and bridge threads.

## 3. Implement and test the gateway improvements

Write invariant and failure tests before each change. Make each optimization
independently selectable or directly comparable with a preserved binary.

### Connection ownership

- On each pinned worker, own the sockets, timers, reusable buffers and a
  local device map backed by generation-checked connection slots. Prefer
  ordinary mutable ownership. Keep any RefCell borrow out of await points.
  Avoid shared locks in local lookup. Share immutable ciphertext when that
  avoids copies. Keep memory bounded and use randomized hashing.
- SO_REUSEPORT chooses a listener before device authentication. Publish the
  actual authenticated owner as node, worker and session generation. Never
  assume hashing a device ID reveals its socket. A hash may locate a directory
  shard. Compare the existing directory with local lookup plus owner routing.
  For A use stable logical ownership independent of thread migration.
- Preserve single-session fencing across nodes. Test concurrent logins,
  reconnect on another core or node, stale routes, old cleanup after a new
  attach, reused slots and in-flight fan-out. A stale generation must never
  deliver to a different device or remove a newer session.

### Idle memory and I/O

- Compare ordinary reusable buffers, small lazy buffers released after idle,
  and Compio managed reads backed by kernel buffer selection. Check the
  actual compio-net and compio-driver implementation and kernel support.
  A userspace buffer checked out before awaiting a read can still tie up
  one buffer per idle socket. Verify pool occupancy while sockets are idle.
- Bound memory per core and per connection. Return receive buffers promptly
  after TLS processing. Test partial TLS records, fragmented frames, pending
  reads during outbound traffic, cancellation, pool exhaustion, refill,
  oversized frames, slow senders and shutdown. Ensure progress with every
  pool slot occupied. Avoid spin loops and unbounded fallback allocations.
- Track retained TLS and WebSocket buffers separately from the receive pool.
  Measure idle memory before and after a burst. Do not claim zero-copy or
  allocation-free operation without measuring copies and allocations.

### Cross-core routing

- Compare the existing inbox, one bounded Crossfire MPSC per destination and
  bounded SPSC rings per ordered worker pair for fixed-owner variants. Use
  genuine single-producer ownership. At N workers budget N × (N − 1) rings.
  Match total queue bytes per destination and disclose actual capacities.
  Evaluate hot-pair saturation and idle scanning cost.
- Group fan-out by actual destination worker. Compare per-item notification,
  batched sends and coalesced wakeups. Use the runtime's waker first. Trial
  eventfd only as a separate Linux option if profiles justify it. Bound batch
  size, maximum delay and work per turn. Flush sparse traffic promptly.
  Preserve per-device order across producers through the durable sequence.
- Test enqueue versus consumer sleep, missed wakeups, fairness, continuous
  hot senders, queue full, cancellation and shutdown. Model custom wakeup
  logic with deterministic concurrency tests. Prefer safe existing primitives.
  Count wakeups and syscalls per delivered envelope in separate profile runs.

### Backpressure and durability

- Bound outbound queues by both bytes and item count. Bound in-flight writes,
  buffer pools and retry work. Isolate slow readers. Shed only explicitly
  ephemeral events. Never infer encrypted message type or discard receipts
  based on a silent flag. Disconnect stalled sockets with bounded deadlines
  and verify durable replay after reconnect.
- Preserve store-before-acknowledge, authenticated device ACKs, deletion and
  retention rules, ordered gap-free delivery and client deduplication. A TCP
  flush or broker offset commit never substitutes for a device ACK. Test
  process loss after storage, after notification and before ACK.
- Keep the Redis and Iggy experiments separate from runtime attribution.
  Compare the SDKs with native clients using equivalent authentication,
  idempotence, persistence, partitions, batch limits, outstanding work and
  checkpoint semantics. Include real subscribers, Redis Cluster redirects,
  resubscription, broker restarts, bounded queues and ambiguous writes.
  Verify stored bytes and offsets independently. Report any remaining Tokio
  dependencies, runtime bridges or unsupported operations.

## 4. Prepare the host and harness

Create one documented CLI under bench/ with preflight, build, smoke, compare,
profile, soak, summarize, resume and cleanup actions. Extend existing tools
when practical. Supply a quick working example and a full unattended command.
Keep a run manifest, stable seeds, per-run histograms and a machine-readable
result schema. A failed trial must never reuse an old result file.

Record CPU model and topology, SMT siblings, NUMA, RAM, kernel, virtualization,
cgroup limits, file descriptor and ephemeral port limits, governor, storage,
filesystem, NIC or loopback, kernel settings and tool versions. Probe actual
io_uring creation and provided buffer support under current permissions.
If unavailable, mark D or E unsupported and continue the other comparisons.
Never silently substitute polling or weaken host policy.

Reserve disjoint physical cores for gateway, load generator and backends.
Keep siblings out of competing roles. Use one NUMA node initially. Test
affinity, SMT and cross-NUMA placement separately where available. Prefer a
separate generator host for high load. On one PC, verify generator headroom,
port capacity and CPU isolation. Scale down explicitly if constrained.
Avoid swapping or exhausting host memory. Report generator-limited runs.

On macOS or another non-Linux host, implement portable changes, run the
available correctness tests and smoke trials, and leave the exact Linux
command ready. Do not present those numbers as Linux io_uring results.

## 5. Workloads and measurement protocol

Use three layers. Isolate socket and codec costs with a transport benchmark,
then run the complete authenticated gateway with an in-memory mailbox, then
run end-to-end TLS with persisted Iggy and Redis/Valkey on isolated resources.
Use real disk for durable claims. Include at least two gateway processes for
cross-node tests. Keep plaintext, tmpfs and echo results separately labeled.

Start with a short smoke run for every supported variant. Use a staged matrix
instead of multiplying every option together. Give all eligible engines the
same primary workloads. Run 1, 2, 4, 8 and higher physical core counts where
resources permit. Include the repository's existing beta workload and targets.

| Scenario | Exercise |
|---|---|
| Idle | 1k, 10k, 30k and 100k authenticated TLS sockets where feasible, then burst and return to idle |
| Direct | 64 B, 256 B, 1 KiB and 16 KiB valid payloads, local and cross-worker delivery |
| Groups | 8, 64 and 256 members, larger only when supported, report sends and recipient deliveries separately |
| Skew | Uniform, hot groups, 80/20 targeting and one overloaded destination worker |
| Mixed | Simultaneous direct traffic, group bursts, explicit ephemeral traffic, churn and idle clients |
| Slow consumers | 1%, 5% and 10% throttled or stalled clients, measure unaffected peers separately |
| Recovery | Rolling reconnects, simultaneous reconnect storm, node restart, broker outage and replay |
| Capacity | Increasing open-loop offered load, sustained overload, then return to normal |
| Soak | At least 30 minutes per finalist, then an opt-in 24-hour validation on appropriate hardware |

Use the same deterministic offered arrival schedule, payload distribution,
sender population, group membership and fault timeline per paired trial.
Respect production rate and group limits. Increase independent senders where
necessary. Separate intentional rate-limit tests. Record actual locality and
fan-out distribution. Use fresh equivalent storage state for each trial.

- Use open-loop arrivals for latency and capacity. Timestamp scheduled send,
  actual dispatch, durable acknowledgement and client receipt with monotonic
  clocks. Avoid coordinated omission. Include generator lateness, queueing,
  timeouts and outstanding work. Use a single clock domain for end-to-end
  timings or quantify synchronization error. Never drop failed samples from
  the outcome summary.
- Pilot to locate saturation. Compare identical absolute offered rates below,
  near and beyond the first saturation point, plus each engine's own capacity
  curve. Define sustainable throughput before the full run using applicable
  repository SLOs, checker success, stable backlog and completed work.
  Freeze thresholds and comparison rules before seeing the final samples.
- For primary trials use at least 30 seconds warmup, 120 seconds measured,
  a defined drain interval and five independent paired rounds. Balance and
  randomize engine order with a recorded seed. Repeat noisy or close cases
  with additional paired rounds. Keep short exploratory runs separate.
  Record failed and excluded runs with reasons. Report sample sizes and flag
  unsupported tail percentiles. Use paired run-level differences and uncertainty
  intervals. Never average percentile values into a pooled percentile.
- Report offered, accepted, persisted, delivered and acknowledged rates,
  p50/p95/p99/p99.9, timeout and retry counts, worst worker and slow-client
  isolation. For groups report per-recipient and last-recipient latency.
  Report reconnect and full catch-up time separately. Verify all expected
  deliveries after drain, with explicit accounting for offline recipients.
- Measure process and total CPU, CPU per million deliveries, RSS/PSS,
  incremental idle bytes per socket, kernel socket memory, peak and retained
  memory, queue depths, allocation counts, context switches, migrations,
  cache misses, syscalls and wakeups where supported. Separate profiling from
  timed runs. Collect perf profiles and flamegraphs for representative cases.
  Report unavailable counters rather than estimating them.

## 6. Verify and deliver

Run formatting, strict Clippy, targeted tests, relevant workspace checks,
protocol and delivery checkers, Autobahn, concurrency tests and dependency
gates. Run applicable fuzz or sanitizer checks separately. Distinguish existing
failures from regressions. Reject performance wins with correctness failures,
weaker guarantees, unbounded resources or a missing real driver.

Write docs/reports/linux-gateway-comparison.md and a proposed decision entry.
Include a concise service recommendation, exact commands, hardware, driver
proof, build manifests, test outcomes, raw sanitized data paths and plots of
latency versus load, scaling, idle memory, fan-out and recovery. Show matched
and tuned results separately. Attribute improvements to the smallest measured
change. Compare against both Tokio baselines, including unfavorable results.

Finish with what passed, what remains blocked, and which optimizations to
keep or discard. Prioritize correctness, then sustainable throughput under
latency targets, p99.9, memory, CPU and maintenance cost. If the differences
are small, noisy or hardware-specific, keep the current default. Do not
change the production runtime as part of this experiment.
