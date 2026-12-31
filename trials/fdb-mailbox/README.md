# The mailbox on FoundationDB

A trial: the server's [`Mailbox`](../../crates/mailbox/src/lib.rs) trait on FoundationDB, to compare
with the Iggy mailbox the server uses. Nothing in the server depends on it. The results are in the
[report](../../docs/reports/2026-12-30-server-latency.md#the-mailbox-on-foundationdb).

- [`layout.rs`](src/layout.rs): every key and value.
- [`writer.rs`](src/writer.rs): stores sends, one transaction per batch.
- [`lib.rs`](src/lib.rs): reads, ACKs, expiry and forgetting.
- [`secrets.rs`](src/secrets.rs): keyed hashes and the server's own seal.
- [`lock.rs`](src/lock.rs) and [`xwing.rs`](src/xwing.rs): lock each message for its device, and the
  device's side. [Why, and what it needs](../../docs/proposals/device-held-mailbox-keys.md).

## What it does not do

- **Metadata stays a while.** FoundationDB keeps deleted rows in its files until it reuses the page.
  Nobody but the device opens the message, but with the master key and a device's ID one can still
  count its envelopes.
- **No TLS** to FoundationDB, no metrics, no `serve` integration, no backup or restore.

## Run it

It needs Linux (or macOS with FoundationDB installed), libclang, and `libfdb_c` 7.3 from the same
release as the server.

```sh
export FDB_CLUSTER_FILE=/etc/foundationdb/fdb.cluster
cargo test --lib --test live --test unopenable
FDB_DATA_DIR=/var/fdb/data cargo test --release --test files -- --nocapture
FDBSERVER=/usr/sbin/fdbserver FDBCLI=/usr/bin/fdbcli cargo test --test kill -- --nocapture
STORE=fdb SENDERS=64 SECS=6 WRITERS=16 cargo run --release
STORE=none cargo run --release   # what the locks alone cost
STORE=iggy IGGY_ADDR=127.0.0.1:8090 IGGY_PASS=... SENDERS=64 SECS=6 cargo run --release
```

`kill` starts three FoundationDB processes of its own on ports 4710 to 4712 and kills each in turn.

## Reconnect with a backlog

Use disposable stores. From this directory, with the connection settings above, run each line
separately. A positive `BACKLOG` selects this test instead of the timed send loop.

```sh
export DEVICES=128 READERS=32 BACKLOG=160 SIZE=4096 PAGE=256 ACK_MS=50
STORE=iggy IGGY_CACHE_MIB=64 cargo run --release
STORE=iggy IGGY_CACHE_MIB=256 cargo run --release
STORE=fdb cargo run --release
```

[The workload](src/reconnect.rs) fills each device sequentially with random single-device sends,
retrying its first send once. Up to `READERS` devices fill in parallel. Once all are full it drains
up to `READERS` at a time, verifies every sequence and byte, and ACKs each page. A failed operation,
a wrong result or a mailbox still pending after the 30 s verification window fails the run.
Allow memory for a copy of the entire backlog in the benchmark client.

- `fetch` times each nonempty mailbox read. `first_page` includes verifying the first page.
  `device_drain` runs through the final ACK submission. Both device timings include the trial's
  chain lookup once at reconnect and opening messages on the simulated phone.
- `all_drained_us` includes scheduling and one final empty read per device.
  `all_empty_us` measures from the same start until every pending count reads zero. This includes
  polling overhead and says nothing about when old disk bytes disappear.
- `IGGY_CACHE_MIB` limits the adapter's sealed records. The benchmark defaults to 256 MiB,
  delivery to 64 MiB. The broker and OS may still cache reads.

See the [comparison and limitations](../../docs/reports/2026-12-31-mailbox.md).

## Compare fan-out

See the [measurements and tradeoffs](../../docs/reports/2026-12-31-fanout.md). Use disposable
stores. Before and after the writer change, build the binary with the same flags and save each
version separately. Use separate Cargo target directories for the two revisions. The
benchmark changes can run independently of the writer change.

```sh
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
cargo build --release --locked
export DEVICES=10000 SECS=3 ACK_MS=50 CYCLE=1 CHECK_ALL=1 WRITERS=32 IGGY_CACHE_MIB=64
export SEED=865201 SENDERS=16 RECIPIENTS=1000 SHARED=1 SIZE=4096 GROUPS_FIXED=10
STORE=fdb target/release/songbird-trial-fdb-mailbox
STORE=iggy target/release/songbird-trial-fdb-mailbox
```

- `GROUPS_FIXED=0` draws a new set of distinct devices per send. A positive value partitions
  the first `GROUPS_FIXED * RECIPIENTS` devices into disjoint sets. Each sender always targets
  the set given by its index modulo `GROUPS_FIXED`. Use 1 for a single busy set.
- `SHUFFLE_GROUPS=1` shuffles the active devices once before forming fixed sets. This avoids
  forcing every five consecutive device IDs to touch all four Iggy partitions.
- `SEED` repeats the choices per sender. The duration is fixed, so the number of completed sends
  and their interleaving vary. The mailbox prefix, device keys and server secrets remain fresh.
- `CHECK_ALL=1` with `CYCLE=1` checks the returned sequences and waits up to 30 seconds for
  every touched inbox to reach zero pending. `empty_ms` is verification time after the sequence
  check, including the cost of counting. Each ACK is submitted immediately after the store.
- `fanout_writers` counts distinct local writers that completed a batch containing a multi-device
  request. It measures distribution over the run, not the number simultaneously committing.
  The second line of retry metrics counts writer transaction retries, excluding ACKs.

## Replicated mailbox traffic

Use only disposable stores. Start a triple FoundationDB cluster and three Iggy 0.10
brokers in one VSR cluster with the default replication factor set to all. Give the
two Iggy delivery instances an isolated Valkey for leases. The test generates a private
CA, two delivery identities, an isolated stream, temporary key directories and a new
FoundationDB prefix. It shuts down both instances before deleting the stream on success.
Run the binary from this directory after building as above. Supply `FDB_CLUSTER_FILE`,
`IGGY_ADDR`, `IGGY_PASS` and `VALKEY_URL` in the environment.

```sh
export MIX=1 DEVICES=4096 SECS=120 RATE=120 SEED=865201 IGGY_CACHE_MIB=64
STORE=fdb target/release/songbird-trial-fdb-mailbox
STORE=iggy target/release/songbird-trial-fdb-mailbox
```

- Two mailbox instances alternate sends. The device reads from one instance and the
  other verifies its pending count at the end. Use a power of two for DEVICES, at least
  16. Both instances share a process and the same four-thread driver.
- RATE is the base offered sends per second. Each 30-second period ends with a
  five-second burst at three times that rate. Up to 64 stores can be outstanding.
  Scheduled latency includes backlog. Store latency starts when the task runs.
- The seeded trace selects 1, 2, 5 or 16 devices in proportions 55/30/13/2. Sixty
  percent of starting devices are drawn from a hot eighth of the population. Recipient
  sets repeat. Per-device envelope sizes are 256, 1024, 4096 and 16384 bytes in
  proportions 60/30/8/2. Contents and secrets are freshly randomized.
- Three tenths of devices start offline and return in waves at 40%, 60% and 80% of
  the test duration. A different fifth goes offline halfway through and reconnects
  at 90%. ACK timers batch cumulatively over 100, 300, 800 or 2000 ms. One send in
  100 is retried intentionally with the original idempotency key.
- Device tasks check the returned sequence and real payload before acknowledging.
  FoundationDB includes device-key registration before timing, then chain lookup
  and opening on reads. Reconnects measure time from the scheduled return until
  the first and last verified envelope scheduled during that outage. Online means
  online at the scheduled send time, even if a disconnect intervenes.
- A PASS requires contiguous sequences, matching bytes, successful replays and empty
  mailboxes after ACKs. Verify the Iggy replica lines and the final exit code too.
  Record FoundationDB replication health with fdbcli before and after each run.
  This is a synthetic mailbox workload. It exercises fetches for online recipients
  too. The live WebSocket fast path is measured separately.

## Compare the native delivery path and the SurrealDB adapter

Use only disposable databases and an isolated Valkey on a trusted test network.
The trial uses plaintext database connections. The benchmark creates a random
SurrealDB database under `bench` on each run and leaves it for inspection.
Use a dedicated instance you can dispose of afterward. Set `SURREAL_ADDR` to
a local host and port and supply the test root password through `SURREAL_PASS`.
Start the repository-pinned 4.0.1 with a fresh `surrealkv://…?sync=every`
store. Supply `FDB_CLUSTER_FILE` for the separate FoundationDB benchmark.
Record the actual replication status of each cluster.

```sh
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
cargo build --release --locked --bin songbird-trial-fdb-mailbox
export MIX=1 DEVICES=4096 SECS=60 RATE=120 SEED=865201 MIX_INFLIGHT=64
export MIX_NODES=2 COMP_IO=1
STORE=surreal target/release/songbird-trial-fdb-mailbox
STORE=fdb target/release/songbird-trial-fdb-mailbox
```

- `MIX_NODES=1` shares a single mailbox instance across senders and readers.
  Two instances exercise independent writers and cross-instance reads.
  `COMP_IO=1` runs the database writers on Compio. Zero selects Tokio.
  The mixed workload generator runs on Tokio in both cases. Its direct fetch
  calls execute on the generator. The separate socket test exercises the
  actual delivery session executor. These options apply to SurrealDB and
  FoundationDB. Use the existing Iggy harness for that SDK.
- The full socket fixture uses the same eight client pairs and checks acceptance,
  exact bytes, sequence numbers, routing counters and an empty mailbox after ACKs.
  Export `SONGBIRD_TEST_VALKEY` with the isolated Valkey URL. Set
  `SONGBIRD_TEST_SURREALDB` and `SONGBIRD_TEST_SURREALDB_PASS` for the
  SurrealDB case. Toggle `WS_REVERSE=1` versus unset to alternate runtime order.
  Run from this trial directory for FoundationDB and from the repository root
  for the other two tests.

```sh
WS_PER_PAIR=1500 cargo test --release --locked --test direct_ws -- --nocapture
cd ../..
WS_PER_PAIR=500 cargo test --release --locked -p songbird-delivery --features jemalloc --test direct_ws -- durable_surreal_delivery --nocapture
WS_PER_PAIR=32000 WS_TLS_ONLY=1 cargo test --release --locked -p songbird-delivery --features jemalloc --test direct_ws -- --exact direct_delivery --nocapture
cargo test --release --locked -p songbird-router --features compio-links --test direct_live
SONGBIRD_TEST_COMPIO=1 cargo test --release --locked -p songbird-mailbox --features compio-rpc --test surreal_live
```

The default delivery binary can run Compio for direct routing with the shared
development SurrealDB store and no request gate. The production requirements
for Iggy and policy checks are unchanged. The FoundationDB fixture registers
device keys before timing. A shipping client still needs enrollment and
offline envelope opening. Neither a test client nor the mixed workload is a
production migration path.
