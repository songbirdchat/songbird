# Server latency: directory, routing and mailbox

Three changes, each measured before and after on 30 December 2026.

| Part | Before | After | State |
| --- | --- | --- | --- |
| A device change reaches the other nodes | 1,104 ms p50, 1,700 ms p99 | 3.8 ms p50, 8.0 ms p99 | On |
| A message reaches a session on another node, 20,000/s | 0.38 ms p50, 1.00 ms p99 | 0.10 ms p50, 0.43 ms p99 | Built, off (`backend = "direct"`) |
| One send stored, on FoundationDB instead of Iggy | 0.87 ms p50, 1.76 ms p99 | 1.07 ms p50, 2.21 ms p99 | Trial only |

## What the numbers are, and are not

- Apple M5 Pro, macOS 27.3. The stores, and everything in the routing and mailbox tests, ran in one
  Podman virtual machine: Linux 7.2.7, aarch64, 8 CPUs, xfs. In the directory test the client ran on
  macOS and the stores in the virtual machine.
- One machine: there is no network between nodes. A real network adds its round trip to every hop.
  `direct` has fewer hops than Valkey, and FoundationDB has more than Iggy.
- A virtual disk: an fsync here is not a server's fsync. Compare the stores with each other and do
  not read the values as what a server would do.

## Directory changes

200,000 devices of 100,000 accounts; the time from the commit until another node's senders see the
change ([directory_bench](../../crates/send/examples/directory_bench.rs)).

| | Changes | p50 | p99 | max |
| --- | --- | --- | --- | --- |
| Before: poll each second, read every device again | 60 | 1,104.5 ms | 1,699.9 ms | 1,748.3 ms |
| After: read only what changed, on a notice | 100 | 3.82 ms | 8.00 ms | 10.25 ms |

The check on each send costs the same (277 ns before, 283 ns after). A change made by the worker
carries no notice and is found by the one-second poll. So is any change while `valkey-hot` is down;
that case was tested for correctness, not timed.

**New data on the server:** the table `dirlog` holds the account IDs of the last 1,024 directory
changes, without a time or a kind, and loses an account's rows when the account is deleted. It is in
the [field inventory](../server-fields.toml) and the [threat model](../THREAT_MODEL.md).

## Routing between nodes

Three nodes in one process, 10,000 devices, 1 KiB envelopes, release build
([router_bench](../../crates/router/examples/router_bench.rs)). `direct` uses mutual TLS as in a
deployment; Valkey is spoken to in plain text, which flatters it.

| | Valkey p50 / p99 | Direct p50 / p99 |
| --- | --- | --- |
| Send to inbox, 1,000/s | 0.279 / 0.541 ms | 0.164 / 0.356 ms |
| Send to inbox, 5,000/s | 0.321 / 0.771 ms | 0.125 / 0.374 ms |
| Send to inbox, 20,000/s | 0.376 / 0.999 ms | 0.101 / 0.429 ms |
| A device connects | 0.277 / 0.377 ms | 0.133 / 0.224 ms |
| Send to a device that is offline | 0.113 / 0.186 ms | 0.139 / 0.213 ms |
| Most per second, 256 in flight | 193,236 | 195,488 |

One run each. `direct` is slower for an offline device, because every node is asked. Its peak was
132,652 per second until the node links wrote frames in batches.

The [cluster drill](../../bench/cluster/local_cluster.py) restarted each of three nodes, killed each
with SIGKILL, then reconnected everyone at once, on either router: no message lost, repeated or out
of order.

`valkey` stays the default. Changing to `direct` needs every delivery node and `api` stopped at once
([runbook](../RUNBOOKS/delivery.md#routing-between-nodes)).

## The mailbox on FoundationDB

The [follow-up comparison](2026-12-31-mailbox.md) measures reconnects and retries with the
device locks enabled. The table below times the original store call. Its ACKs are queued without
fetching the messages, and the sample of pending counts cannot verify every deletion.

FoundationDB 7.3.79 (one process, `single`, `ssd-redwood-1`) and Iggy 0.10.0 (two shards, a 512 MiB
pool, four partitions) with the server's own Iggy mailbox. Both fsync before they confirm a send,
seal every envelope and remember idempotency keys. The same client ran the
[same workload](../../bench/stores/src/workload.rs) against each in turn: 256-byte envelopes, each
acknowledged once stored. Median of three rounds of 5 s; the
[trial's guide](../../trials/fdb-mailbox/README.md) has the commands.

| Senders, recipients of each send | Iggy: sends/s | p50 / p99 | FoundationDB: sends/s | p50 / p99 |
| --- | --- | --- | --- | --- |
| 1, one device | 1,024 | 0.87 / 1.76 ms | 834 | 1.07 / 2.21 ms |
| 64, one device | 23,552 | 2.75 / 5.90 ms | 9,487 | 6.12 / 17.0 ms |
| 1,024, one device | 216,130 | 4.24 / 13.6 ms | 15,119 | 65.6 / 112 ms |
| 64, five devices | 9,274 | 6.22 / 16.9 ms | 3,634 | 11.8 / 38.1 ms |
| 16, 1,000 devices, one shared 4 KiB body | 1,202 | 11.6 / 23.3 ms | 36 | 372 / 564 ms |

No send failed, and every device's `seq`s were complete and unique, in every round. In the last
row some of FoundationDB's ACKs were still waiting half a second after the sends stopped.

An earlier set of rounds was thrown away: the Mac's disk filled up, Iggy got an I/O error and shut
down rather than serve what it could not confirm.

**FoundationDB's settings were not the limit.** Six processes with separate roles gave a similar
peak and a slower single send (2.4 ms p50). With six processes, 4 writers instead of 32, `ssd-2` and
`memory-2` all stayed between 15,000 and 22,000 sends/s. Under load one storage process used a whole
core while the disk was 13 % busy: a small, busy data set stays on one storage process. A larger
cluster that has split the data should store more; that was not measured.

### When a machine dies

Three FoundationDB processes with every commit on two of them (`double`), each killed in turn with
SIGKILL and restarted, while 20 devices were sent messages
([kill test](../../trials/fdb-mailbox/tests/kill.rs)), three runs:

- 286,265 sends confirmed; none lost, repeated or out of order.
- Sends waited 4.5 to 5.5 s after each kill in the two runs that timed each one. The longest wait in
  the first run was 12.6 s.
- Four more runs came later, with keys the device holds: 338,194 sends, again nothing lost, repeated or
  out of order. In two of them sends waited 24.5 s and 16.6 s. Together with the 12.6 s, three of seven
  runs had such a wait. In the one that was timed closely it began when the second process was killed,
  7 s after the first came back. The cause was not found.
- The processes shared one machine, so this shows recovery from a dead process, not from a dead
  machine or a cut network.

Iggy is deployed as one server. While it is down nothing can be stored, and if its disk is lost the
undelivered messages are lost too: [no backup brings them back](../RUNBOOKS/delivery.md#restoring-the-mailbox-from-a-backup).

### What FoundationDB would replace

| Lines of code, without comments and unit tests | |
| --- | --- |
| Iggy mailbox (`crates/mailbox/src/iggy`) | 6,928 |
| of these, the key store (`keys.rs`) | 1,131 |
| of these, partition ownership and failover (`cluster.rs`) | 909 |
| FoundationDB mailbox (`trials/fdb-mailbox/src`) as measured above | 1,082 |
| the same with [keys the device holds](../proposals/device-held-mailbox-keys.md), its side included | 1,632 |

**Deleting is not enough.** The Iggy mailbox destroys each message's key within about a second of the
ACK. FoundationDB keeps a deleted value in its files until it reuses the page. The trial was
measured above without an answer to this. It has one since: messages are locked for the device, and the
server keeps no key that opens them. That adds 0.04 ms to a single send and takes 16 % off the peak
([proposal, costs and tests](../proposals/device-held-mailbox-keys.md)).

The trial has no TLS, metrics, configuration, backup or runbook yet.

### What Signal does

Signal's public server has had a FoundationDB message store since 2025, and an experiment that writes
messages to it alone since 19 October 2026 (`storage/foundationdb/FoundationDbMessageStore.java` at
`398888f`, release 7.3.76). The code does not say how much live traffic uses it.

It avoids one cost of this trial. The key of a message is a versionstamp, which FoundationDB assigns
at commit: no counter is read, and two sends to one device do not conflict over one. Our `seq` is
gap-free (invariant 2), so every send reads and writes a counter per recipient; how much of the
difference that explains was not measured. Signal also spreads accounts
over several clusters and splits a large fan-out into transactions of at most 1 MB.

### What it means

FoundationDB is worth having for what happens when a machine dies, not for speed. Before it could
replace Iggy:

1. Decide on [keys the device holds](../proposals/device-held-mailbox-keys.md): it changes the protocol
   and the apps.
2. Try versionstamps for the order in the store. Clients would need another way to notice a gap, or
   `seq` would be given out when a device reads.
3. Bring a send to 1,000 devices down from 0.4 s.
4. Repeat the kill test on three machines, with a cut network and a lost disk.

Iggy stays the mailbox until then.

## Not checked

- Object storage (RustFS) and LiveKit were not running: the tests that need them were skipped.
- `deploy/ansible/roles/songbird/tests/replicas.py` was extended for `direct` but not run.
- No test ran on more than one machine.
