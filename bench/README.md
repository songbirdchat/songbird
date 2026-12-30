# Benchmarks and recovery drills

Choose a harness by workload. Each Rust benchmark has its own Cargo workspace
and lockfile. Run commands from the repository root unless a guide says otherwise.

| Workload | Harness | What to measure |
| --- | --- | --- |
| Device lookup and cross-core routing | [directory](directory/src/main.rs) | Lookup latency, throughput and dropped messages |
| HTTP request encoding | [http-codecs](http-codecs/README.md) | Request size and codec costs |
| WebSocket echo | [runtime-echo](runtime-echo/src/main.rs) | Transport overhead without message storage |
| Mailbox implementations | [stores](stores/src/main.rs) | SurrealDB, Valkey and Iggy under the same workload |
| Mailbox on FoundationDB | [fdb-mailbox](../trials/fdb-mailbox/README.md) | The same workload on a trial store and on the production Iggy mailbox |
| Directory changes | [directory_bench](../crates/send/examples/directory_bench.rs) | Time from a committed device change until senders see it |
| Router latency | [router_bench](../crates/router/examples/router_bench.rs) | Inbox latency through Valkey and directly between nodes |
| Delivery throughput | [delivery](delivery/suite.sh) | Sustained load, reconnects and delivery correctness |
| CPU scaling | [scaling](scaling/scale.sh) | Throughput as the worker count changes |
| Multi-node routing | [cluster](cluster/local_cluster.py) | Delivery across nodes and recovery after interruption |
| Sealed sends | [sealed](sealed/suite.sh) | Server CPU per request and handshake |
| Membership changes | [group-membership](group-membership/README.md) | Message sizes, update costs and client convergence |
| Private group recovery | [group-recovery](group-recovery/README.md) | Restart, interrupted changes and stale service state |
| Backup and restore | [backup](backup/restore-drill.sh) | Recovery time, loss, duplicates and ordering |

## Check the fixtures locally

These checks use Python's standard library and the recorded synthetic inputs.
They do not start a service or contact a device.

```sh
python3 -m unittest discover -s bench/cluster
(
  cd bench/group-membership
  python3 check_access.py < fixtures/access.csv
  python3 check_adds.py fixtures/adds-mac.csv fixtures/adds-iphone.csv
  python3 check_live.py fixtures/live-phone.csv fixtures/live-sim.csv
  python3 check_reads.py fixtures/reads.csv
  python3 check_study.py fixtures
  python3 check_transfer.py fixtures/transfer.csv
  python3 summarize.py < fixtures/epochs.csv | diff -u fixtures/totals.csv -
)
```

## Run a live comparison

Use disposable services, synthetic accounts and a dedicated working directory.
The scaling and recovery scripts can restart processes, clear storage or replace
database state. Read the selected script's prerequisites and inspect its target
paths before running it.

Record the revision, build profile, CPU allocation, storage backend, transport,
device count, send rate and duration. Compare a baseline and candidate under
the same conditions. Report delivery errors alongside latency percentiles and
throughput. See [restore drill results](../docs/RUNBOOKS/drills.md) for an
example of separating measured recovery time from deployment targets.
