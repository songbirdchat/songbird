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
