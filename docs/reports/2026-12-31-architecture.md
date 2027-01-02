# Songbird · Recommended architecture for PR 9

**Use one shared FoundationDB mailbox for undelivered device envelopes. Keep SurrealDB for the account and device registry. Route active sessions directly over mutually authenticated Compio links. Retire the Iggy mailbox after staged migration and recovery drills.** The performance evidence supports this direction. It does not justify a production cutover yet.

## Critical path

```text
Mobile / desktop encrypted outbox
    │  stable logical send ID, ciphertext per device
    ▼
Delivery on Compio   ◀── API send fallback over an authenticated service link
    │  validate sender, policy, entitlement and recipient device set
    ▼
FoundationDB transaction
    │  idempotency + per-device counters + entries + expiry metadata
    │  durable commit
    ├──▶ sender acceptance
    ├──▶ local session or direct mTLS peer ──▶ device persists ──▶ cumulative ACK
    └──▶ offline wake-up queue ──▶ push provider
              reconnect or missed announcement ──▶ ordered mailbox fetch
```

A successful send means the server committed the message. An acknowledged device has persisted its contiguous prefix. A read receipt is a separate application event. Preserve those distinctions in the UI and metrics.

## Decisions by boundary

| Owner | Decision and reason |
|---|---|
| Client, session and FFI | Keep a single Rust client core for mobile and desktop. Persist outbox state before the first attempt. On ambiguous commits retry the same logical send and reconcile device changes before expanding the audience. Test a killed app between persistence and ACK. |
| API and registry | Keep accounts, directory, policy and entitlements in SurrealDB. Share the send contract between HTTP and WebSocket ingress. The current API uses IggySender. Replace that ingress before enabling the new backend. Preserve role restrictions on the service link. |
| Delivery | Use one Compio reactor per listener core and bounded queues to the peer sockets and mailbox writers. Keep TLS, upgrade, Sockudo framing, authorization, store, route, fetch and ACK on the native path. Make registry and request-gate clients native before enabling deployed traffic. The host can run telemetry and lifecycle separately. |
| FoundationDB | Use multiple independent transaction writers. Group overlapping recipients when possible, relying on transactions for cross-node correctness. Commit counters, entries, idempotency result, expiry and relevant group epoch together. Keep shared-body reference changes atomic. Place admission limits on bytes as well as sends. Never split a logical all-or-nothing send across commits without a protocol change. |
| Routing and Valkey | Keep Valkey for discovery and existing rate limits. The session owner remains authoritative. Local lookup, last-known peer, then bounded fanout suffice for a small cluster. Measure probes per send, particularly for offline devices. Add expiring owner hints only if misses grow expensive. Reconnect and partition recovery must still drain the mailbox. |
| Worker and push | Retain the persistent jobs queue for wake-ups and cleanup. The gap between a durable commit and scheduling a wake-up deserves an explicit reliability budget. If lost wakes exceed it, add a coalesced wake-up intent to the mailbox transaction, dispatch it asynchronously and deduplicate by device. Keep device deletion and retries idempotent. |
| Groups and media | Keep the separately verified private group log, membership recovery and attachment storage. Mailbox expiry and a user's replicated history have different lifetimes. Store references or small encrypted envelopes in the inbox. |
| Calls, billing and proxy | Preserve their independent provider, credential and failure boundaries. Delivery should read local entitlement snapshots. Neither a provider call nor room coordination should block a durable send. |

## Why this split

The existing Iggy implementation has to maintain a mutable per-device view, deletion keys, partition ownership, standby state and replay on top of a log. The operational cost is substantial even when cached reconnects are fast. FoundationDB gives the mailbox a direct ordered transactional representation. It still leaves key lifecycle, cleanup, application idempotency, rate control and recovery to Songbird. SurrealDB could reduce the number of products if it handled both roles, but the measured mailbox adapter has a single writer per process and needs coordination between writers. The registry benefits from isolation from reconnect bursts.

The application should have **one authority for each inbox**. Avoid accepting writes independently into two backends. Also avoid treating the registry and FoundationDB as one atomic transaction. Version device sets and policy snapshots. Fail closed on stale authorization, coordinate deletion with generation checks, and test a device removal racing a send.

## Release plan

1. **Keep the current production gates.** Replay a synthetic trace or an isolated shadow workload. Prevent shadow notifications and ACKs from reaching real devices. Track scheduled write and verified read p99, full reconnect time, conflict retries, queue depths, lost wakes, duplicate delivery and final pending counts.
2. **Close the protocol gaps.** The trial pre-registers device keys. Ship enrollment, rotation, offline opening, replacement, revocation and restore tests. Exercise old clients and the HTTP fallback. Prove an ACKed envelope stays inaccessible after restore. A cleared database row alone does not demonstrate the key-retirement guarantees of the current deployment.
3. **Prove failure behavior.** Use independent hosts and disks. Run realistic device skew and reconnect storms, remove a host during commits, interrupt a reply after commit, restart writers cold and restore a backup. Require zero missing accepted messages, sequence reuse or unauthorized replay. The local triple configuration reported zero zones of availability tolerance.
4. **Cut over with a write fence.** For a prelaunch migration, pause both ingress paths, drain in-flight writes, preserve pending ciphertext, high-water marks, replay records, key versions and expiry, then compare per-device state before switching all readers and writers. If old ciphertext cannot be safely converted, drain it with the original reader first. Never reset sequences just because the inbox is empty. A rollback after new writes needs reconciliation under another fence.
5. **Remove Iggy-specific work only after verification.** Retire the partition lease, key-store replication and replay paths once no reader, deletion job, deployment check or rollback depends on them. Keep generic jobs and discovery. Keep Tokio as a benchmark control until the Compio path demonstrates comparable tails under sustained load.

## Code reviewed

The design follows `crates/send/src/lib.rs`, `crates/mailbox/src/{lib,surreal}.rs`, `crates/mailbox/src/iggy/`, `crates/router/src/direct.rs`, `services/api/src/main.rs`, `services/delivery/src/{config,main,session}.rs`, `trials/fdb-mailbox/src/`, `crates/session/src/lib.rs`, the message lifecycle and the delivery, private-group and job runbooks. The peripheral service recommendations are a boundary review. They have no new service-level load tests in this report.
