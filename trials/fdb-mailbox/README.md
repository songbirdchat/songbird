# The mailbox on FoundationDB

A trial: the server's [`Mailbox`](../../crates/mailbox/src/lib.rs) trait on FoundationDB, to compare
with the Iggy mailbox the server uses. Nothing in the server depends on it. The results are in the
[report](../../docs/reports/2026-12-30-server-latency.md#the-mailbox-on-foundationdb).

- [`layout.rs`](src/layout.rs): every key and value.
- [`writer.rs`](src/writer.rs): stores sends, one transaction per batch.
- [`lib.rs`](src/lib.rs): reads, ACKs, expiry and forgetting.
- [`secrets.rs`](src/secrets.rs): keyed hashes and sealing.

## What it does not do

- **An acknowledged message can still be opened** by someone who has both FoundationDB's files and
  the master key, until FoundationDB reuses the page. The Iggy mailbox destroys the message's own
  key within about a second (`crates/mailbox/src/iggy/keys.rs`).
- **No TLS** to FoundationDB, no metrics, no `serve` integration, no backup or restore.

## Run it

It needs Linux (or macOS with FoundationDB installed), libclang, and `libfdb_c` 7.3 from the same
release as the server.

```sh
export FDB_CLUSTER_FILE=/etc/foundationdb/fdb.cluster
cargo test --test live
FDBSERVER=/usr/sbin/fdbserver FDBCLI=/usr/bin/fdbcli cargo test --test kill -- --nocapture
STORE=fdb SENDERS=64 SECS=6 WRITERS=16 cargo run --release
STORE=iggy IGGY_ADDR=127.0.0.1:8090 IGGY_PASS=... SENDERS=64 SECS=6 cargo run --release
```

`kill` starts three FoundationDB processes of its own on ports 4710 to 4712 and kills each in turn.
