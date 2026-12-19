# Shard-local Compio clients

Local experiment under [D-0364](../../docs/DECISIONS.md). No service depends on this crate.
See the [benchmarks and limitations](../../docs/reports/compio-clients.md).

Run one Compio runtime on each worker thread. Give each shard its own clients.
Use `Endpoint::tls(addr, server_name, config)` with a validating rustls configuration
and early data disabled. Plain TCP is limited to `Endpoint::loopback`. Endpoints have a
five-second operation timeout by default. Pick a smaller deadline with `with_timeout`
where appropriate. Set a separate overall deadline for multi-node operations.

## Redis and Valkey

The command connection uses RESP2 with redis-rs command encoding and value conversion.
It does not negotiate RESP3 or accept unsolicited pushes. Supply only trusted command
shapes with one reply per command. Use binary arguments for untrusted values.
Never log raw replies or command arguments.

```rust,no_run
use songbird_compio_clients::{Endpoint, Result, valkey::{Auth, Client}};

async fn send(ep: Endpoint, auth: Auth, notifications: &[(&[u8], &[u8])]) -> Result<u64> {
    let mut client = Client::new(ep, Some(auth));
    client.connect().await?;
    // In a worker, reuse this client across batches.
    let counts = client.publish_batch(notifications).await?;
    Ok(counts.iter().sum())
}
```

- Use `query` for one command and `pipeline` for up to 1,024 commands. Inspect each
  returned value for server errors. Request and response budgets are each 8 MiB per
  connection per exchange. Packed PUBLISH reuses command and count buffers. Counts
  indicate Redis subscribers and say nothing about device delivery.
- For many callers, `Manager::start(client, capacity)` owns the connection in a Compio
  task. A bounded Crossfire MPSC admits up to 1,024 pending jobs with a conservative
  64 KiB encoded limit per job. The worker drains up to 64 at once, with a Crossfire
  oneshot per reply. A full queue returns `Busy`. Avoid blocking Redis commands.
- `Cluster::new(endpoints, auth)` takes an explicit set of IP endpoints. Call
  `refresh` at startup. Supply the actual routing key to each query. All keys in one
  command must share a slot. The client follows up to five attempts on single commands,
  caching MOVED and issuing ASKING for temporary ASK redirects. Unknown destinations
  fail closed. Pipelines group calls by primary, execute concurrently and restore input
  order. Inspect both per-call errors and Redis error values. Each primary has its own
  reply budget. Refresh after topology changes and reconcile partial outcomes.
- Use a separate `pubsub::Subscriber` per shard and destination. Use `Mode::Classic`
  with PUBLISH, or `Mode::Sharded` on `cluster.primary(channel)?` with `spublish`.
  Only the first join and last leave reach the server. Up to 16,384 channels of
  1–256 bytes and 1,024 interleaved messages totalling up to 8 MiB are supported.
  A cancelled pending receive discards the socket. Reconnect to restore confirmed
  subscriptions, or rebuild them on the new primary after a move. Always reconcile
  missed notifications from durable state. Pub/Sub is lossy.

## Iggy

Use the SDK or deployment tooling to provision streams and topics. Connect once with
`iggy::Client::connect`, discover a named topic with `partition`, and retain that
partition across reconnects. A client has one in-flight request. Pass a batch of up
to 4,096 `RawMessage` records for one partition to `append`. The wire frame limit
is 32 MiB. The caller owns batching, producer ID, epoch and sequence. Preserve the
producer token across ambiguous failures and advance the sequence only on confirmation.

`poll` takes a numeric consumer and explicit offset. It borrows the receive buffer,
with lazy record validation. Check every record and the expected count before making
a checkpoint. Auto-commit is disabled. Call `store_offset` only after satisfying the
application's durability and acknowledgement requirements. A socket flush cannot
authorize deletion of an undelivered message.

On interrupted I/O, treat write outcomes as unknown. Reconcile before resubmitting
any write. Redis opens a new connection on the next call. Iggy needs a new login.
Stop on incarnation changes. Only partition discovery retries transient Iggy status 58.
The client has no automatic Iggy failover, group assignment or topic administration.

## Reproduce

From the repository root with dependencies available locally, run

```sh
cargo test --locked -p songbird-compio-clients
python3 crates/compio-clients/tests/cluster.py
python3 crates/compio-clients/tests/cluster.py --redis
cargo build --locked --release -p songbird-compio-clients --example compare --features compare
python3 crates/compio-clients/tests/local_publish.py
```

The Python fixtures need local valkey-server and valkey-cli, or a cached
`docker.io/library/redis:8.10.2` for the Redis cluster test. The host benchmark uses
the default Cargo target directory. The opt-in `compare` feature brings in Tokio
and the SDK for the comparison only. Linux builds can add `uring` to require that
the comparison runs on `io_uring`.

Run `target/release/examples/compare` with dedicated disposable loopback servers.
Set `SB_REDIS_ADDR` (IP and port) and optionally `SB_REDIS_PASS` for Redis.
Set `SONGBIRD_TEST_IGGY` (IP and port), `SONGBIRD_TEST_IGGY_USER` and
`SONGBIRD_TEST_IGGY_PASS` for Iggy. Use test credentials only. The benchmark
publishes synthetic messages, creates a fresh persisted stream and leaves it for
disposal with the test instance. Set `SB_SAMPLES=1000` for the VM comparison.
CSV rows contain engine, operation, batch size, timed batches, p50 ns, p99 ns
and items per second.
