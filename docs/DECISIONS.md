# Decisions

Every "X versus Y" choice, new dependency, `unsafe` exception and owner decision is recorded here,
newest first. Performance decisions cite the benchmark run (hardware, kernel, configuration, numbers).

## Template

```
## D-NNNN — <title>

- Date: YYYY-MM-DD
- Status: proposed | accepted | superseded by D-NNNN
- Decided by: owner | agent (with owner approval)
- Context: what forced the decision
- Options considered: X, Y, ...
- Evidence: benchmark runs, tests, proofs (with links)
- Decision: what was chosen
- Consequences: what this rules in or out; what to revisit and when
```

## Open owner decisions

- Less metadata than Signal (D-0333): M1's gate (`MDH-M1.md`, branch `metadata-m1`) was
  **approved by the owner on 2026-12-16** ("Approve the gate"), with its §1 rows (the day a
  device was added, creation and passkey days, the keyed username, the directory's commitments).
  The owner directed M2 to proceed on 2026-12-18 (D-0354). Its gate is open. The
  IP-hiding relay was dropped.
- Two §1 rows found by D-0333's field check (`MDH-M1.md`, "Merged with `main`"): group photos
  (D-0240) and group access-key hashes (D-0331), stored without a row, were **approved by the
  owner on 2026-12-16** ("Approve both rows"). Still open: whether to drop `gavatar.at`, which
  nothing reads.
- M3's plan (D-0333, `MDH-M3-plan.md`): **approved by the owner on 2026-12-16** ("Approve the
  plan"), all five decisions as recommended, including that the server stops validating MLS
  commits (reversing D-0065 §1). Built after M2; M3a, the spike, starts when M2's gate passes.
- Prompt 11 gate (`P11-gate.md`, D-0127 to D-0134): **approved by the owner on 2026-11-19**
  ("Approve all"), with the threat-model rows (§1, §3.27, §3.28, §4, §6). PR #70 waits for the
  owner to merge. Still the owner's: App Store Connect, Google Play and Mollie test accounts
  (the real sandbox runs; the App Store's steps for TestFlight are in `docs/runbooks/billing.md`,
  D-0321); counsel on VAT records and the legal-request process; before release,
  the shipped token and support keys and the Apple root's hash.
- Prompt 11 plan (`P11-plan.md`, D-0126): **approved by the owner on 2026-11-19** ("Approve
  all"), every recommendation: a separate `billing` service, anonymous monthly tokens, the plans
  and limits table, Mollie, unlinked Family seats, the vault unlinked from the account, outreach
  limits automatic and suspension by moderators, sealed support tickets, the legal tooling,
  Teams schema only, the app's M7.
- Prompt 10 gate (`P10-gate.md`, D-0120 to D-0125): **waiting for the owner**. M1–M5 and the
  security review's fixes are done; the gate's items pass. For the owner: approve the gate with
  the threat-model rows (§1, §3.27, §6); register the Google, Microsoft and Dropbox OAuth apps.
- Prompt 10 plan (`P10-plan.md`, D-0119): **approved by the owner on 2026-11-19** ("Approve
  all"), every recommendation: account recovery in scope, the 64-character recovery key with a
  check, the vault owned by an account (unlinking re-decided in Prompt 11), recovery by the
  identity key plus the PIN or passkey when set, 5 GiB and 100,000 chunks per vault until Prompt
  11, third-party clouds' sign-in on desktop once the OAuth apps are registered, `mod_dav` in CI.
  Still the owner's: registering the Google, Microsoft and Dropbox OAuth apps. M1 is next.
- Prompt 9 gate (`P09-gate.md`, D-0102 to D-0108; PR #67): **approved by the owner on
  2026-11-18** ("Approve the gate"): M1–M6 and the security review's fixes, with the threat-model
  rows (§1, §3.26, §4, §5). Still open: the GDPR Article 8 ages to confirm with counsel before
  release (§5); device and parental linking between two real phones; presence and nudges from the
  app once app-core (A2) exists.
- Prompt 9 plan (`P09-plan.md`, D-0101): **approved by the owner on 2026-11-18** ("Approve
  all"), every recommendation, the scope inventory included (every Settings row made real except
  Prompts 10, 11 and 14's; host-only rows after the whole app is built). A supervised child may
  delete their own account. M1 (the record store) is next.
- Native camera module (`CAM-plan.md`, D-0110): **approved by the owner on 2026-11-18**
  ("approve all on the camera plan", relayed by the Prompt 9 session), every recommendation:
  the minimal Android host now (its push parts stay deferred), "connect a camera" for a
  primary without one, video clips on Windows and Linux later, portal then V4L2 on Linux,
  `unsafe` in `songbird-camera`'s platform modules only, link codes only from the live camera.
  Still the owner's: a physical iPhone and the personal team for the iOS checks (question 4).
- Camera gate (`CAM-gate.md`, D-0111 to D-0117; PR #68): **approved by the owner on 2026-11-18**
  ("Approve both"): M1–M5 and the security review's fixes, with the gate's open items left open;
  the IJG licence for `jpeg-encoder` only (D-0117). Still the owner's: a physical iPhone and the
  personal team for the iOS camera check.
- Prompt 8, M4 and M5 rest (D-0099): **deferred by the owner on 2026-11-18 until the whole app
  is built** ("lets do this after we have the whole app built"): the Xcode and Gradle host
  projects (APNs token, PushKit with CallKit, FCM, UnifiedPush, ConnectionService), the Apple
  bundle IDs and filtering entitlement, the Firebase Android app, and the real-provider checks
  (APNs sandbox wake-up, VoIP on a physical iPhone, FCM on the emulator).
- Prompt 8 gate (`P08-gate.md`, D-0095 to D-0100; PR #65): **approved by the owner on 2026-11-18**
  ("Approve all"): M1, M2, M3, M6 and the first part of M4 and M5 with the security review's
  fixes; the four threat-model §1 rows (`SILENT`; push registrations in their own database; call
  rings on their own job stream; a ring's timing seen by Apple). Still the owner's: where alerts
  go (email, ntfy or Matrix). The rest of M4 and M5 is deferred until the whole app is built.
- Prompt 8 plan (`P08-plan.md`, D-0094): **approved by the owner on 2026-11-18** ("Approve
  all"), every recommendation, desktop without a push service included. Still the owner's: where
  alerts go (email, ntfy or Matrix; M3 builds with the receiver left to configure); before M4,
  the bundle IDs `chat.songbird.app` and `chat.songbird.app.notify`, the App Group and the
  filtering entitlement request (and whether to enrol an organisation first); before M5, the
  Android app in Firebase `songbird-6fab1`.
- App UI and A1 design (D-0092, `apps/ui`, `docs/design/`): the four-tab IA without Status, the brand
  (feather mark, Dusk violet palette, system fonts), and the mock-first plan; usability tests still to run.
- Prompt 7 gate (`P07-gate.md`, D-0086 to D-0091; PR #62): **approved by the owner on 2026-11-17**
  ("all green you can merge"): M1 to M5 and the
  security review's fixes; nine threat-model §1 rows (a live 1:1 call with its two accounts for at
  most 24 h, a live group call, LiveKit's state, call budgets, the LiveKit secret, call links,
  lobbies, webhook marks, the deny set). Before production: the `calls.` and `turn.` names, their
  certificates and DNS, `[api.calls]` and `[calls]` with their secrets, load tests on the
  production host class, a fuzz run of the two new targets.
- Prompt 7 plan (`P07-plan.md`, D-0085): **approved by the owner on 2026-11-17**, every
  recommendation: 1:1 calls name the callee for the call's life only, Signal-style keys for call
  links, 32 video / 128 audio-only participants, a dedicated Valkey for LiveKit and a second IPv4
  per calls host for TURN/TLS on 443.
- Prompt 6 gate (`P06-gate.md`, D-0079 to D-0084; PR #61): **approved by the owner on 2026-11-17** ("i approve"): M1 to M5
  and the security review's fixes; the benchmarks and the choices they drove (AES-256-GCM, parallel
  16 MiB parts with tus removed, no caching proxy); five threat-model §1 rows (resumable grants up
  to 24 h, upload budgets, downloads by capability, packs, GIF queries). Before production: the
  GIPHY key and terms, and `[api.media]` on every `api` node. Prompt 6 is done once PR #61 merges.
- Prompt 6 plan (`P06-plan.md`, D-0079): **approved by the owner on 2026-11-17**, every recommendation: downloads without
  device authentication, size limit and budgets, pack lifetime, GIF provider and design.
- Prompt 5 follow-ups (`P05-followups.md`, D-0075 to D-0078; PR #60): **approved by the owner
  on 2026-11-17** ("approve all"): the three milestones and the review's fixes; the four
  threat-model §1 rows (the service key and its queued removals in group state, the prune
  marks, link proof keys in the roles extension, the keyed channel record in `valkey-hot`);
  D-0077's fallback to the per-node budget while `valkey-hot` is down; and not rotating the
  router's `cluster_secret` while groups exist, until key rotation is built (D-0075). Done
  once PR #60 merges.
- Prompt 5 gate (`P05-gate.md`, D-0070 to D-0074; PR #59): **approved by the owner on 2026-11-17**
  ("approve all"): M2–M5, the benchmarks and the caps they set (1,024 devices per group, 2,048
  per private channel, X-Wing by default), the seven threat-model §1 rows (roles, metadata,
  change log, invite links, join requests, communities, claimed KeyPackage references), and the
  three follow-ups as future work: server-proposed removal of deleted devices
  (`external_senders`, D-0073), a link proof members can check (D-0071), a cluster-wide channel
  budget (D-0072). Prompt 5 is done once PR #59 merges.
- Prompt 5, M1 (`P05-M1.md`, D-0066 to D-0068): **approved by the owner on 2026-11-16**
  ("Approve all three"): the milestone, the two threat-model §1 rows (group state; pending
  fan-outs) and the three MPL-2.0 licence exceptions for the test harness. M2 (roles,
  permissions, metadata, change log) is next.

- Prompt 5 plan (`P05-plan.md`, D-0065): **approved by the owner on 2026-11-16** ("Approve
  all"), every recommendation. Delivered receipts in large groups: primaries only from 33
  members (D-0065 §5).
- Public channels: not in Prompt 5 (D-0065 §4); whether to build them stays the owner's, after
  legal review.
- WhatsApp interop legal gate (Prompt 14).
- Second EU provider (D-0009): Hetzner only for now (D-0042); the Scaleway code stays dormant.
- Public domains: the owner holds `songbird.chat` (D-0046). Still to decide: which names under it
  serve the client endpoints and the web domain for proxy links (D-0011). The upstream names in
  `deploy/proxy/proxy.example.toml` are placeholders until then.
- Licence for the repository (README says all rights reserved until chosen).
- Deployment access model: SSH as root with a key, through one bastion restricted to admin ranges
  (D-0014). Alternatives: WireGuard-only access, a non-root deploy user with sudo.
- D-0045 (CI on GitHub-hosted runners for the public repository): branch `ci/hosted-public` merged
  on 2026-11-15 (it carried PR 37, closed with it). Still the owner's: do **not** register the D-0039 runners for this
  repository; set the organization's Actions budget to $0 with "stop usage"; in the repository's
  Actions settings require approval for workflows from all external contributors (it was
  "first-time contributors" on 2026-11-14).
- D-0046 (public repository): enable secret scanning with push protection and private
  vulnerability reporting (the security-advisory link needs it; both were off on 2026-11-14),
  protect `main` (required checks and a review; a collaborator with write access exists), and
  choose a licence (none yet: the code is visible, all rights reserved).
- GitHub environments `staging` and `production` with required reviewers, and their secrets
  (`SOPS_AGE_KEY`, `DEPLOY_SSH_KEY`), must be created by the owner before `deploy.yml` can run.
- Prompt 2, milestone 2 (report `docs/reports/P02-M2.md`):
  - D-0029: the mailbox store is Apache Iggy (owner's decision). Still to confirm: Iggy is
    pre-1.0 (storage format changed between 0.9 and 0.10); its container needs io_uring allowed
    in seccomp. (The 14 hours acknowledged ciphertext stayed on disk is answered by D-0031:
    unopenable within about a second of the ACK, deleted within minutes.)
  - D-0030: official Iggy SDK (owner's decision) brings 153 crates (exempted, audit backlog) and
    `ring` as an unused transitive dependency. Proposed wording for the constitution's locked
    stack: "All TLS and cryptographic operations we perform use rustls with aws-lc-rs. Another
    crypto library may appear only as a transitive dependency of an owner-approved crate, unused
    by our TLS or crypto paths, named in DECISIONS." Not written into the constitution until the
    owner approves it.
  - D-0025: own minimal SurrealDB client instead of the official SDK (264 crates); SurrealDB no
    longer holds the mailbox, but keeps accounts and devices from Prompt 3.
  - D-0028: benchmark compio (owner's suggestion) against per-core Tokio in M3; changing the
    runtime touches the locked stack. Decided: per-core Tokio stays (owner, after D-0032's
    measurement: compio +2–4 %); io_uring is measured again in M7.
- Prompt 2, milestone 3 (report `docs/reports/P02-M3.md`): gate approved by the owner on 2026-11-12.
- Prompt 2, milestone 4 (report `docs/reports/P02-M4.md`): gate approved by the owner on 2026-11-12. D-0034
  (Valkey routing, owned partitions over node links, replicated key stores) decided by the agent
  under the owner's delegation; the owner may revisit it. New dependency `redis` (with `arcstr`,
  `async-lock`, `xxhash-rust` under BSL-1.0), exempted pending audits.
- Prompt 2, milestone 5 (report `docs/reports/P02-M5.md`): gate approved by the owner on 2026-11-13.
  The two further threat-model rows (the sealed job queue and the hashed request nonces) were
  approved by the owner on 2026-11-15 with the Prompt 2 final gate; D-0036 decided by the agent under the owner's standing
  instruction. Provider credentials (2026-11-13): an APNs sandbox key and a least-privilege FCM
  service account exist outside the repository and were verified against Apple and Google;
  waking a real device waits for the apps; production keys go to SOPS at deployment.
- D-0037 / D-0044 (report `docs/reports/P02-send.md`): **approved by the owner on 2026-11-14**
  ("Approve both"): D-0044's routing (`api.` admitted to node links for the store of a send
  only) and its two threat-model rows. Prompt 2's final gate (report `docs/reports/P02-final.md`):
  **approved by the owner on 2026-11-15** ("Approve all four"). Prompt 2 is done; its go-live checks
  (24-hour soak, durable latency on the `ccx33`, the 2-hour RTO drill) run after every phase is finished.
- Prompt 3, milestone 1 (report `docs/reports/P03-M1.md`, D-0048): gate **approved by the owner
  on 2026-11-15**, with its four threat-model §1 rows (account identity key and invite count;
  invite code hashes; keyed IP-range throttle records; used challenge nonces).
- Prompt 3, milestone 2 (report `docs/reports/P03-M2.md`, D-0049): gate **approved by the owner
  on 2026-11-15** ("Approve both"), with its four threat-model §1 rows (username hashes;
  username key verifiers; username links; keyed throttle records).
- Prompt 3, milestone 3 (report `docs/reports/P03-M3.md`, D-0050): gate **approved by the owner
  on 2026-11-15** ("Approve both"), with its two threat-model §1 rows (device public keys and
  prekeys; keyed throttle records).
- Prompt 3, milestone 3b (report `docs/reports/P03-M3b.md`, D-0051): gate **approved by the owner
  on 2026-11-15** ("Approve both"), with its threat-model §1 row (KeyPackages). M4 split by the
  owner (2026-11-15): M4 (devices: QR linking, the signed device list, limits, removal) then M4b
  (two-step PIN, passkeys with Songbird's own minimal WebAuthn verifier, multiple accounts on one
  device).
- Prompt 3, milestone 4 (report `docs/reports/P03-M4.md`, D-0052): gate **approved by the owner
  on 2026-11-15** ("Approve both"), with its four threat-model §1 rows (the signed device list
  and device flags; link token hashes; provisioning channels; keyed throttle records).
- The rest of Prompt 3 in one pass (owner, 2026-11-15: "lets do the rest of milestones in one"):
  M4b (D-0053), M5 (D-0054), M6 (D-0055) and M7 (D-0056, the final gate `P03-gate.md`) on one
  branch and one PR (#54). **Approved by the owner on 2026-11-16** ("i approve everything"): the
  Prompt 3 gate, M4b–M7 and the six threat-model §1 rows. The owner also decided to **adopt
  `akd` for key transparency now** (D-0057, built in PR #55, **approved by the owner on 2026-11-16**).
  Prompt 3 is done.
- D-0035 (RustFS replaces Garage, owner's decision): the `rustfs/rustfs:1.0.5` image is pinned by
  tag only, because Docker Hub was unreachable from the agent's sandbox. Pin its digest in
  `deploy/compose/compose.yaml` and `deploy/ansible/group_vars/all.yml` before the next deployment
  (`docker buildx imagetools inspect rustfs/rustfs:1.0.5`).

## Decisions

## D-0364 — Evaluate shard-local Compio clients for Redis and Iggy

- Date: 2026-12-18
- Status: proposed, isolated on the experimental `codex/compio-linux` branch.
- Handoff: use the [Linux gateway prompt](prompts/02b-linux-gateway.md).
  The earlier D-0359 and D-0360 trials also included Axum work, which
  is separate from this branch. Their results describe the original checkout.
- Decided by: agent following the owner's request for thin clients and Crossfire
- Scope: retain Redis Pub/Sub and the current service configuration. The owner
  deferred the direct mesh. No runtime switch or dependency trust changes.
- Choice: use Compio 0.19.2 sockets and compio-tls 0.10.0 (futures-rustls) for
  rustls I/O. Use redis-rs 1.8.1 without its asynchronous driver, crc16 0.4.0
  for Redis hash slots and itoa for packed length fields. Use Crossfire 3.1.23
  (crossfire-utils and pointers) for bounded manager work and one-shot replies.
  Reuse iggy_binary_protocol 0.12.0 and checked bytemuck header reads for Iggy
  framing. Keep the Tokio SDK comparison behind a feature. Use rcgen only
  for test certificates.
- Evidence: [measurements and checks](reports/compio-clients.md). On M5 Pro
  host loopback, packed PUBLISH batches of 32 reached 1,129,486 items/s with
  40.5 µs p99 against redis-rs at 740,970 items/s and 59.7 µs. No subscribers.
  Persisted Iggy batches in the VM reached 28,302 versus 28,043 items/s,
  within run variation. No conclusion on production delivery throughput.
- Follow-up: keep the review gate open. Measure subscriber fanout, recovery,
  allocations and Linux io_uring under representative load before integration.

## D-0360 — Native Compio delivery sockets and Axum HTTP routes

- Date: 2026-12-18
- Status: proposed, local only. Revises the trial in D-0359.
- Decided by: owner requested a native comparison and Axum for the other REST endpoints.
- Context: the split adapter retained Tokio I/O, a reader task, a message
  channel and a flush for each frame. The first group run exceeded the
  configured sender limit.
- Decision: keep Tokio as the default. Under `compio-ws`, use Compio's
  net, time, bytes and polling features, rustls and sockudo-ws's public
  Protocol codec directly. Remove the trial's tokio-util adapter. Opt in
  to `compio-uring` for Linux driver measurements (io-uring 0.7.16).
  Reject polling fallback in that build on Linux. Retain the shared Tokio
  backend clients. Reuse Axum and tower-service for billing, the LiveKit
  webhook and the shared admin routes, preserving the bounded HTTP listeners.
- Evidence: [native runs and checks](reports/native-compio.md). Apple M5 Pro,
  Darwin 27.2.0, one worker, TLS, 64 devices, 256 bytes, 2,000 sends/s.
  Median steady p99 was 334 µs on Tokio and 421 µs on Compio.
- Consequences: the VM could run the polling comparison only. Keep the
  existing sandbox and D-0016 policy. 36 versions still need audit coverage.

## D-0359 — Local Axum routing and Compio WebSocket trial

- Date: 2026-12-18
- Status: proposed, local only. D-0032 and D-0036 still apply to deployed services.
- Decided by: the owner requested the trial and kept the D-0016 audit gate open.
- Options considered: retain the existing Hyper dispatcher and Tokio delivery,
  replace both by default, or evaluate the two changes independently.
- Decision: route the local API through Axum 0.8.9 with defaults off.
  `tower-service` connects the router to the existing Hyper HTTP/1 listener
  and its connection limits. Keep signed URIs intact, stream request bodies
  and pass the socket peer through extensions. Family handlers retain their
  own authentication, limits and error responses.
- Build delivery with `cargo build --locked -p songbird-delivery --bin songbird-delivery --features compio-ws`
  to run Compio 0.19.2 workers and the sockudo-ws 3.1.1 Compio split stream.
  `tokio-util` adapts the socket for the existing rustls and upgrade path.
  `futures-util` tracks local connections through shutdown. The worker keeps
  a pending read alive across mailbox events and reserves a single message
  slot before reading. Tokio still provides timers and backend clients.
  Keep the polling driver and the existing deployment sandbox.
- Evidence: see the [local transport checks](reports/transport-trial.md).
  On an Apple M5 Pro, Darwin 27.2.0, single worker, 64 loopback devices,
  256-byte messages and a target of 2,000 sends/s, reconnect p99 was
  3,249 µs on Tokio and 14,426 µs on Compio. Keep Tokio as the default.
- Consequences: `cargo vet --locked` reports 37 versions missing
  `safe-to-deploy`. No new trust or exemptions. Require review coverage,
  Linux measurements and protocol checks on the Compio path before adoption.

## D-0358 — Android 13 minimum for the native app

- Date: 2026-12-18
- Status: implemented for Play internal testing, starting with 0.1.1 (6).
- Decided by: the owner requested a newer minimum. The agent selected Android 13.
- Context: the previous minimum was API 26. Release lint reported two uses of
  `InputStream.readNBytes` in sticker imports that require API 33.
- Options considered: retain a bounded compatibility reader for older devices,
  require Android 13, or require a later version. Android 13 is the first
  version supporting both calls. No later API was needed for this change.
- Decision: set the app minimum to API 33 and retain target API 36. Drop the
  legacy write permission and the gallery permission prompts for Android 8–9.
- Consequences: devices through Android 12L cannot install this update. The
  native library can still target an older ABI. The app manifest controls
  installation. See the [tester runbook](RUNBOOKS/android-testers.md).

## D-0357 — Pin the TestFlight transparency log and VRF keys

- Date: 2026-12-18
- Status: the limited unsigned reads are live on the TestFlight API. Internal
  TestFlight builds 0.1.0 (8) and (9) carry the pins. The M2 gate remains open.
- Decided by: owner chose the existing TestFlight server over SSH as the
  source of the public keys. The build and validation details are implementation choices.
- Context: the previous local release build lacked the pair needed to verify
  directory proofs. A first-contact API response cannot establish these pins.
- Decision: embed [the public pair](../config/testflight/kt.json) for both
  TestFlight slot counts. The API log key signs heads. The API and publisher
  use the same VRF key. The keys were derived on the SSH host and only public
  values were exported. SHA-256 of the decoded log key followed by the VRF key
  is `80dc2668075f0332dee8fb16623eb7f67808f94dfa24aa903a3f95f4cd9139d6`.
  The offline build check and a Rust test pin this digest. A separate HTTPS
  check compares the deployment to the manifest and cannot update it.
- Consequences: changing keys requires independent verification and a planned
  client rollout. The app still verifies device-list signatures immediately.
  Directory checks remain advisory and retry without sending credentials.
  See the [runbook](RUNBOOKS/delivery.md) and [M2 evidence](reports/MDH-M2.md).

## D-0356 — Four sealed slots for the iOS TestFlight beta

- Date: 2026-12-18
- Status: accepted for TestFlight. The M2 gate remains open.
- Decided by: owner (four slots by default for beta, currently TestFlight only).
- Context: the iOS shell links a prebuilt Rust library. The repository has no
  separate beta build channel. Changing the session crate's default would affect
  the Android and desktop builds too.
- Decision: `scripts/build-core.sh ios` and `ios testflight` use the release profile
  with `songbird-ffi/testflight` forwarding to `songbird-session/sealed-pool`.
  Use `ios testflight-single` for one slot with the D-0357 pins.
  Development builds keep one slot.
  An explicit TestFlight build refuses a development backend. See the
  [delivery runbook](RUNBOOKS/delivery.md).
- Evidence: [D-0355 measurements](reports/MDH-M2-pool.md). On iPhone 18 Pro Max
  over Wi-Fi, two alternating keys used 69.5% fewer TLS bytes. The unpaced run
  rose from 27 to 104 requests/s. Some paced p99s increased.
- Consequences: the choice is compiled into the core. Existing installations
  require a new build. Retain the capacity, battery and tail-latency checks
  before deciding on wider rollout.

## D-0355 — Compare four scoped idle connections with one

- Date: 2026-12-18
- Status: implemented for evaluation. D-0356 selects four slots for TestFlight.
- Decided by: owner (try four slots), agent (feature flag, eviction and measurements).
- Context: alternating between two keys forced a handshake on every D-0354 send.
  Using one shared socket across keys would expose their association (D-0352).
- Decision: `songbird-session/sealed-pool` opts into four idle connections per client.
  Keep the original scope, time limits and no-resumption policy for each. Evict the
  least recently used idle entry. Both configurations actively expire idle sockets
  and clear the whole set on backgrounding and delivery reconnect.
- Evidence: [transport comparison](reports/MDH-M2-pool.md). On M5 Pro loopback,
  28 alternating sends needed two handshakes with four slots. Unpaced throughput
  rose from 1,221 to 6,961 requests/s. Unpaced p99 results were mixed. On an
  iPhone 18 Pro Max over Wi-Fi, alternating two keys used 69.5% fewer TLS bytes.
  Unpaced throughput rose from 27 to 104 requests/s. Some paced p99s increased,
  and the whole-phone power difference reversed on the second run.
- Consequences: more sockets can be open at once. Simultaneous closes can expose
  relationships. Test fleet connection capacity and full-client energy costs before
  changing the default. No new dependency or server field.

## D-0354 — Separate sealed conversations, directory checks and linked-device sends

- Date: 2026-12-18
- Status: built on the working branch, M2 gate open. See [MDH-M2](reports/MDH-M2.md).
- Decided by: owner (proceed with M2 and approve limited unsigned reads and the keyed
  range budget), agent (timers, access-key scoping, proof models and queue policy).
- Context: D-0333, D-0352. Preserve short bursts within one access key. A long-lived shared
  connection would link conversations. A per-request handshake would discard same-key reuse.
- Decision: one reusable burst per client, discarded on a key switch, idle expiry, random
  30–60 s age limit or generation change. Never resume TLS on these connections. Enable
  sealed submission by default where profiles are configured. Preserve explicit opt-out,
  strict client mode and D-0332's separate identified nudge budget.
- Public directory reads use fresh unlinked connections. Only keys, device-list lookup,
  roots and audit are eligible. Budget unsigned reads by HMAC of /24 or /48 under the
  directory throttle key in a separate domain. Identity, username, head and history stay
  signed. New §1 budget and the limited reads approved on 2026-12-18.
- The native messenger delays proof reads, automatic delivered-receipt batches and 1:1 sent
  transcripts independently. The timers are initial policy choices pending phone measurements.
  See PROTOCOL §§4.8–4.9 for limits. No change to group membership visibility.
- Evidence: MDH-M2 records the live tests and the scope of the ProVerif models. The
  [iPhone runs](reports/MDH-M2-iphone.md) measured one handshake for 28 same-key
  sends and 28 handshakes for 28 alternating sends, about 3.6 times the TLS bytes
  of the previous alternating workload. The battery result is inconclusive. No new
  runtime dependencies. No claim of full anonymity or complete protocol verification.

## D-0353 — Queries read records by ID or by index; no filter on `meta::id(id)` alone

- Date: 2026-12-17
- Status: accepted
- Decided by: agent, at the owner's request (an audit after D-0352)
- Context: D-0352 found a sealed send scanning the whole device table, because SurrealDB can't
  use an index for a filter on a record ID's contents (`WHERE meta::id(id)[0] INSIDE $ds`). Every
  `WHERE` in the server crates (195 statements) was checked for the same pattern and for filters
  that no index covers.
- Evidence (SurrealDB 4.0.1, the D-0352 bench data: 30,032 accounts and devices, and 100,000
  `akdroot` epochs written for this):
  - `POST /v1/kt/roots`, which any signed-in account can call: 74 ms filtering on the ID against
    1.9 ms reading the record range `akdroot:[$f]..=[$t]`, and the filter's cost grows with every
    epoch the worker publishes (one per minute at most).
  - `delete_device_rows` (the worker, on each device removal), `device_remnants` and `remnants`
    (deletion checks): 47 ms for the device-table scan against under 1 ms by record ID. All three
    return the same result as before.
  - A `meta::id` filter combined with an indexed field (`account = $a AND meta::id(id)[0]
    NOTINSIDE $ids`) uses the index (`EXPLAIN`: `device_account`); those are kept.
  - Whole-table loads that remain, measured: the device directory 49 ms, access rows
    (`load_access`) 70 ms, the transparency publisher's pending scan 41 ms per minute, the
    inactivity sweep under 1 ms. The two directory loads run on api and delivery whenever the
    directory version changes.
- Decision:
  1. The four queries above read by record ID or record range.
  2. Rule for new queries: a hot or client-triggered query reads by record ID, a record range or
     an indexed field. A filter on `meta::id(id)` alone, or an `OR` across an indexed and an
     unindexed field, is a table scan.
- Consequences: KT audits no longer cost more as the log grows, and device removal no longer reads
  every device. Left as they are, with their cost recorded above: the directory reloads, which grow
  with accounts × directory changes (about 2 s a reload at a million accounts, extrapolated; an
  incremental reload is the fix before that size); the legacy `push_token` count (an empty table);
  `grp_prune` and `standing` filters (small tables). The SurrealDB mailbox's expiry uses an `OR`
  but isn't deployed (Iggy is, D-0029).

## D-0352 — Sealed sends keep their burst connections; the api's access-key lookup reads records, not the table

- Date: 2026-12-17
- Status: accepted
- Decided by: agent, at the owner's request ("build the sealed path load test… test on my
  macbook and decide the best path")
- Context: since D-0330 and D-0332, contacts' messages, receipts and typing reach the api over
  HTTPS on unlinked connections, a burst's connection kept while sends keep coming. P02-M7's
  load suite drives only delivery's WebSocket, so the api's share of the beta's peak (D-0043)
  had never been measured. The owner asked whether Signal's design, one anonymous socket for a
  whole session, would be the better path.
- Options considered: today's burst connections (D-0332); a connection per request (D-0330's
  first design); a long-lived anonymous connection per device (Signal).
- Evidence (report `docs/reports/SEALED-load.md`, new `songbird-loadgen sealed` and
  `sealed-seed`, `bench/sealed/`; real api and delivery binaries, M5 Pro, stores in Docker):
  - Every 1:1 sealed send ran `WHERE meta::id(id)[0] INSIDE $ds` on `device`, a scan of the
    whole table: 16.4 s at 30,000 devices against 0.58 ms by record ID. At that size every
    sealed send timed out with a 503 and starved the api's other SurrealDB work.
  - The api's default cap of 4,096 connections refused up to 14,394 connections a run with
    15,000 people writing every minute. At the beta's peak 12,236 burst connections were open
    at once, about 36 KiB each.
  - With both fixed, the beta's peak in burst mode: 3,503 requests/s (messages, typing, two
    receipts), none refused, 795 handshakes/s, the api at 0.33 of one core (93 µs a request).
  - The api spends about 115 µs per request and about 115 µs per TLS handshake. A connection
    per request carried 3,180 requests/s on 0.54 cores without refusals.
- Decision:
  1. **Sealed sends keep D-0332's burst connections.** A Signal-style socket would save about a
     quarter of the api's CPU at the beta's peak. It would also tie every sealed send of a
     session together, keep a connection per online device (30,000 rather than 12,236), and need
     a WebSocket endpoint the api doesn't have. CPU isn't the limit.
  2. `Registry::access_keys` reads each device by its record ID (`device:[$d]`) in one round
     trip, with the same rules: enabled, not pending, each account once.
  3. The api's default `max_connections` is 65,536.
- Consequences:
  - Sealed sends work at the beta's size; before this they stopped at a few thousand devices.
  - Follow-ups, in the report:
    - the api runs on one core: about 2× headroom at the beta's peak, shared with every other
      api request, so more cores or more api nodes before traffic passes the beta's;
    - `remnants` and `device_remnants` still scan `device` (cold paths);
    - the device directory is reloaded whole on every change, by both services;
    - durable latency on the server's NVMe.
  - `songbird-loadgen` now depends on `songbird-accounts`, `songbird-keys`, `songbird-surreal`,
    `hyper` (with `client`), `hyper-util`, `http-body-util` and `tokio-rustls`. All are already
    in the workspace, so no new crate enters the tree.

## D-0351 — A send that meets a device with no keys yet waits and goes shortly

- Date: 2026-12-17
- Status: accepted
- Decided by: agent
- Context: a newly linked device is `Linked` before it has published its keys: its core
  publishes them first thing after the link, a second or two later. A 1:1 message or delivered
  receipt to the account in that gap met the changed list (a 409), fetched it, got no bundle
  for the new device, and failed to encrypt with `NoSession`. The message stayed in the outbox,
  but `send_text` returned the error, so the app showed a failed send because a contact had just
  linked a desktop. A receipt waited for the next minute's tick (D-0340). Two stack tests failed
  intermittently on this window (`receipts.rs`, and `linking.rs` at the message Ben sends "right
  as it linked").
- Options considered: catching `NoSession` (it also means a session that can't send, a
  permanent fault, so too broad); leaving out the keyless device (the server refuses a send
  that misses a listed device, as it must, or the device would silently miss the message);
  a separate error for "a listed device has no bundle", waited out like a network failure.
- Evidence: `gate_a2::a_send_meeting_a_device_with_no_keys_yet_waits_and_goes` (a laptop
  linked without keys: Alice's message waits as Sending and goes to both of Bob's devices once
  it publishes; Bob's receipt for Alice waits for her keyless laptop and then arrives); the
  `linking.rs` and `receipts.rs` stack tests.
- Decision:
  1. `ensure_sessions` answers the new `Error::KeysPending` when the server holds no bundle for
     a device the verified list names. A session that can't send stays `NoSession`, and the
     server's 404 (no device of the account has keys) is unchanged.
  2. A message that meets it stays in the outbox, still Sending, and the send returns its id,
     as for a network failure. The outbox is told to try again in 1 s (`KEYS_RETRY_MS`).
  3. Delivered receipts that meet it stay queued and ask for the same retry. The session's
     outbox loop (D-0322) now also sends the receipts waiting, and keeps going while either
     waits.
  4. The retry is bounded by that loop: its wait doubles on each try that still waits, up to
     two minutes, and only while connected; offline, the next connect tries again.
- Consequences: no failed send, and no minute-long receipt, when a contact links a device.
  A linked device that never publishes keys (its app quit mid-link and never started again)
  holds its account's 1:1 messages as Sending, tried every two minutes, until it publishes at
  its next start or the owner removes it from the list. That is the same as a send the
  server keeps refusing; revisit if testers meet it.

## D-0350 — Reacting with your own emoticons

- Date: 2026-12-15
- Status: accepted (owner, 2026-12-15: "we should be able to react with custom emoticons too")
- Decided by: owner (the feature) and agent (the format)
- Context: emoticons (D-0347) could go in text but not in reactions. The person reacted to may
  not have the pack, and a pack is shared only by its link (D-0344).
- Decision:
  - **What travels:** as an emoticon in text does, the picture travels with the reaction.
    - `Reaction.picture` is an `AttachmentPointer`: the emoticon encrypted and uploaded like any
      file, for the chat's devices.
    - `picture_sha256` is the plaintext's hash, so reactions with the same emoticon group
      together.
    - `emoji` carries the emoticon's first shortcode, which older apps and notifications show.
    - No pack id or key goes with it, so it never opens the pack.
  - **Checked on arrival (content validation):** a PNG or WebP, 1 byte to 64 KiB, at most
    512 × 512; a 32-byte hash; a shortcode-shaped `emoji`; never with `remove`. A plain emoji
    reaction carries no hash.
  - **Fetched once:** a reader fetches the picture the first time it shows the reaction, and
    checks its size, dimensions and SHA-256 before keeping it by its hash (`reaction_art`,
    schema step 20), so one picture is fetched once however many react with it. The sender
    keeps its own copy at once.
  - **One reaction per person, as always:** an emoji replaces an emoticon and the other way
    round, and `remove` clears either. You can react only with emoticons installed here.
  - **In the panel:** your installed emoticons show after Frequently used, and a reaction chip
    draws the picture, with the shortcode until it arrives.
  - **Who reacted, newest first:** each device keeps the order reactions arrived in (`seq`,
    schema step 20; a changed reaction counts as new), since reactors' counters aren't
    comparable. Messages carry everyone who reacted newest first, for the Reactions sheet's
    "All" tab.
- Evidence:
  - `songbird-content` `tests/reaction_pictures.rs`: the format and 11 ways it is refused.
  - `crates/songbird-ffi/tests/sticker_packs.rs` on the compose stack: someone without the pack
    is refused, the emoticon is sent and arrives with its shortcode, the picture is fetched and
    matches (then read from here), a wrong hash is refused, and an emoji replaces it.
- Consequences: an emoticon reaction is a small upload (at most 64 KiB) per reaction.

## D-0349 — One emoji list in the core, searched in 44 languages, and our own reaction panel

- Date: 2026-12-15
- Status: accepted (owner, 2026-12-15: "we need the best experience for users"; for the
  reaction +, "Our own panel")
- Decided by: owner (one list; our own panel over the system keyboard) and agent (data,
  ranking, storage)
- Context:
  - Each app had its own emoji list: Android a copied table, the desktop the `emojis` crate, iOS
    the system keyboard. They could drift apart, and search knew only English names.
  - Signal shows the trade-off. Its apps build from one pinned dataset but keep a copy each, and
    they download search words per language from Signal's server, which tells it the phone's
    language.
- Decision:
  - **The emoji:** the core's `songbird-emoji` crate holds the one list: every emoji of Unicode
    Emoji 18, in Unicode's order and groups, with skin tones, from the `emojis` crate (D-0348).
  - **Names and search words:** from Unicode CLDR 49, built in for 44 languages
    (`crates/emoji/data/cldr-words.pack`, 2.0 MB, made by `scripts/emoji-words.py`; Unicode
    License v3).
    - Search looks in the phone's language and in English, with case and accents folded.
    - Ranking: the whole name or word first, then a word starting with the query, then one
      holding it; at most 60 results.
    - Nothing is fetched, so no server learns the phone's language or a search.
    - The file is read with every bound checked.
  - **Frequently used and skin tone:** kept in the device's encrypted store (schema step 20),
    never synced or sent.
    - A reaction or a sent text counts its emoji by itself (at most 8 per text). A use halves in
      weight every 14 days, and at most 200 emoji are remembered.
    - Settings can forget them.
  - **The reaction panel**, the same on every app:
    - a search field with a skin-tone button;
    - Frequently used, then the nine groups with a group bar;
    - a long press (right-click on the desktop) offers a toned emoji's six tones;
    - picking reacts at once, and picking your own reaction again takes it back.
    
    The quick bar is the six (👍 ❤️ 😂 😮 😢 🙏), then up to 3 of the most used, then +. On the
    phones no keyboard appears until you search. Emoji the system's font can't draw are hidden.
- Evidence:
  - `songbird-emoji` `catalogue` tests: every language whole; the list once and in order;
    search in English, Romanian with and without accents, and Russian; language tags resolved;
    tones; a damaged file refused.
  - `songbird-app-core` `store::emoji_use` tests.
  - `crates/songbird-ffi/tests/sticker_packs.rs` on the compose stack: a sent text and two
    reactions counted, a stray text refused, the tone kept, the list forgotten.
- Consequences:
  - The apps grow by 2 MB.
  - Android's `emoji.tsv` and the apps' own recents go away.
  - Updating CLDR or Unicode is one script run, recorded here.

## D-0348 — Animated single emoji from Google's Animated Noto Emoji, bundled whole

- Date: 2026-12-15
- Status: accepted (owner, 2026-12-15: "Yes, add them")
- Decided by: owner (to have them) and agent (the set, the format, the players)
- Context: WhatsApp plays some emoji when a message is that emoji alone, and so does Telegram.
  Songbird drew it still.
- Decision:
  - **Which emoji animate:** a message that is exactly one emoji (spaces aside), when Google's
    Animated Noto Emoji has it. That's 879 of the 881 the set lists; Google serves none for ©
    and ® and three flags. Emoji 17 and 18, and every other emoji, stay still and large.
  - **How it plays:**
    - once when it is sent or arrives, and again on a tap, as Telegram's spec says;
    - it rests on its first frame;
    - Reduce Motion, Low Power or the app's animation setting show the first frame only;
    - it never loops on its own.
  - **No fetching:** the set is in the core (`crates/emoji/data/noto-animated.pack`, 10.6 MB): the
    Lottie JSON as Google made it, minified, each animation compressed with raw DEFLATE (flate2,
    already in the tree), behind a sorted index. Nothing is ever fetched at run time, so no
    server, Google's included, learns which emoji arrived. `scripts/emoji-motion.py` rebuilds the
    file and prints its SHA-256. It is committed because the set's source repository has already
    gone (404 since late 2026); only the files on fonts.gstatic.com remain.
  - **Reading the file:** the core reads it with every bound checked: magic and version, a sorted
    index, offsets inside the file, at most 2 MiB unpacked, and the exact length.
  - **The emoji-only count:** `songbird_emoji::only_emoji` counts a message of only emoji the same
    way for every app (1 largest; 2 and 3 a step smaller; 4 or more at text size), with the
    `emojis` crate (MPL-2.0, unchanged, as a library; allowed per crate in `deny.toml`, as for
    `hpke-rs`).
  - **Players:**
    - iOS: Airbnb's `lottie-ios` 4.6.1 (Apache-2.0), pinned exactly in `project.yml`.
    - Android: `com.airbnb.android:lottie-compose` 6.7.1 (Apache-2.0), pinned in
      `app/build.gradle.kts`, with its own dependencies' checksums in
      `gradle/verification-metadata.xml`.
    - Desktop: Linebender's `velato` 0.13 (Apache-2.0 OR MIT, pure Rust) with its vello renderer
      off, and its `kurbo` and `peniko` types. Velato has no GPU-free renderer, so the app
      draws its output with `tiny-skia` (BSD-3-Clause, already in the tree under `resvg`), in
      `apps/desktop/src/rich/lottie.rs`. Frames are drawn off the UI thread (at most 30 per
      second and 120 in all), the last 8 emoji are kept, and nothing needs wgpu or C++.
  - **Licence:** CC BY 4.0. Each app's Licences page credits "Animated Noto Emoji © Google,
    CC BY 4.0", links the licence, and says the files were repackaged, unchanged.
  - **Designs:** the animations are Google's designs, not Apple's or Samsung's, as WhatsApp shows
    Meta's. Nothing imitates a platform's own emoji art.
- The desktop sticker maker, built at the same time (owner, 2026-12-15, after a third-party App
  Store sticker app; only its flow is taken):
  - **The flow:** choose how to cut, then review with text and outline.
  - **Text:** text layers drawn by `resvg` 0.49 (already in the tree under GPUI), so the preview
    and the sticker match.
  - **Smart select on macOS:** Vision's foreground instance masks through `objc2-vision` 0.3
    (Zlib OR Apache-2.0 OR MIT, the objc2 project already in the tree).
  - **Windows and Linux:** they have no system subject lift, so they get a magic wand (a click
    takes similar colours around it) with freehand, square and circle. A bundled model (U²-Net-p,
    Apache-2.0, about 4.7 MB, through `tract`) is to be evaluated before it is added.
- Evidence: `songbird-emoji` tests: the whole set unpacks, lookup with and without U+FE0F and
  with skin tones, damaged files refused, emoji counted.
- Consequences: the apps grow by about 10.6 MB. The set doesn't change unless someone reruns the
  script and records it here.

## D-0347 — Chat scenes and emoticons made on the device; emoji like WhatsApp's

- Date: 2026-12-15
- Status: accepted (owner, 2026-12-15: build the makers "for both"; "choose the best UI/UX
  possible that would make users switch")
- Decided by: owner (the features) and agent (formats and behaviour, from WhatsApp, Telegram,
  Slack and Discord as they are documented)
- Context: the tray had Chat scenes and Emoticons tabs, but nothing in Songbird could make either,
  and emoticons, even installed, were used nowhere. The owner also asked for a full emoji picker
  on the desktop, emoticons typed as text, a + in the reaction bar, and animated single emoji.
- Decisions:
  - **Packs being made have a kind** (stickers, scene, emoticons; sounds go with stickers,
    D-0345). Each kind takes only its own art and words, and publishes as any pack does.
  - **Scenes:** 1 to 10 photos per pack. Each photo is decoded within bounds and turned upright
    (EXIF orientation applied, then dropped; stickers gain the same). It is scaled down to at most
    2560 × 1440, laid over white and encoded as a lossy WebP of at most 1 MiB (lower quality,
    then smaller, until it fits). A shorter side under 320 px is refused. The chat shows the
    cover faintly, on this account's devices only (MSG-64).
  - **Emoticons:** 1 to 150 per pack, each 128 × 128 lossless WebP of at most 64 KiB. Each has 1
    to 8 shortcodes, kept as `:name:` (2 to 30 of a–z, 0–9, `_ - +`), unique in its pack. Found
    by what follows a typed `:` (names starting with it first, at most 24). An emoticon goes
    inside a text as a picture of its own (D-0323): the other person needs no pack and learns
    nothing about it, as a sticker travels alone (D-0344).
  - **Typed emoticons** (`:-)`, `:)`, `;)`, `:D`, `<3`, …) become emoji on the desktop. They are
    converted when the next space or punctuation is typed, never inside a word, a code span or a
    link, and Backspace right after brings the text back. "Replace text with emoji" is on by
    default and can be turned off (WhatsApp for Windows and Slack have the same switch). Phones
    leave it to the system keyboard.
  - **Emoji picker on the desktop, on every system:**
    - search by name and keywords;
    - categories, and frequently used;
    - skin tones;
    - full keyboard navigation (Tab: search, grid, tones, tabs; arrows in the grid; Esc).
    
    macOS's Character Viewer stays one click away.
  - **Reactions:** the quick six (👍 ❤️ 😂 😮 😢 🙏), then the ones recently used, then **+**, which
    opens the full picker with search, recents and skin tones. One reaction per person. Tapping
    another changes it; tapping the same one takes it away.
  - **Big emoji:** a message of only emoji is drawn large: 1 largest, 2 and 3 a step smaller each,
    4 or more at text size.
- Evidence: `songbird-app-core` `pack_art` (scene bounds and shrinking, transparency over white,
  emoticon trimming, shortcodes), `stickers::each_kind_checks_its_own_words`,
  `store::stickers::a_draft_keeps_its_kind_and_its_items_names_and_sizes`; `songbird-session`
  `pack_making`; `crates/songbird-ffi/tests/sticker_packs.rs`
  `scenes_and_emoticons_are_made_shared_and_used` on the compose stack (refusals by kind, a
  scene published, added and chosen; emoticons named, renamed, refused when taken, found by
  prefix, sent in a text and read by someone without the pack).
- Consequences: animated single emoji follow in D-0348.

## D-0346 — Free Plus for everyone while testers can't buy

- Date: 2026-12-15
- Status: accepted (owner, 2026-12-15: "let everything be available for TestFlight builds …
  or make it possible to switch to subscription-only by pressing a button and confirming";
  "Yes, build it")
- Decided by: owner (the feature) and agent (the mechanism)
- Context: there is no company yet, so Apple's Paid Apps Agreement isn't signed and no tester
  can buy a plan (D-0321); every Plus paywall is a dead end, and Plus features go untested.
- Options considered:
  - granting Plus to each tester (`songbird-admin plans grant`): works today, but by hand for
    every account, and testers still see paywalls they can't pass;
  - a build flag that unlocks Plus in TestFlight builds: refused. Limits are enforced by the
    server, an app can't lift them, and a flag in the app is one more thing to get wrong at
    launch;
  - an in-app switch: refused. Anyone's app could reach it, or it would need an operator login
    inside the app;
  - **a deployment-wide floor in the registry (chosen).**
- Decision:
  - `entfloor:v` (level, last day): every account holds at least that level through that day.
    Each service's snapshot reads it with the entitlements, at the higher of an account's own
    plan and the floor. It lapses by date at every reader, like every entitlement (D-0127), and
    setting or clearing it bumps `entver`, so every service reloads within its poll.
  - `songbird-admin plans testing on --days N | off | show`: `--confirm <ns>/<db>` and the audit
    log, like grants. On the test server, `deploy.sh … testing-on [days] | testing-off |
    testing`; `testing-off` explains what changes and asks for OFF to be typed.
  - `GET /v1/entitlements` adds `testing_until`. The apps then replace buying with "Plus is free
    while Songbird is in testing, until <date>", and give notice a week before it ends.
  - Turning it off deletes nothing (D-0126 finding 5): accounts over Free's limits keep what they
    have and can't add more.
- Evidence: `songbird-entitlements` `the_testing_floor_lifts_everyone_until_its_day`;
  `songbird-accounts` `entitlements_live::the_testing_floor_is_set_read_and_cleared_with_the_version`
  (real SurrealDB); `songbird-api` `plans::tests::limits_follow_the_level_and_expire_by_date`
  (limits and the answer under the floor); `songbird-session` `plans` (parsing).
- Consequences: never on in production by accident: `testing` / `show` reports it, and it ends
  by itself on its day. When the company and agreement exist, run `testing-off` and test buying
  in the sandbox (D-0321).

## D-0345 — Animated and sound stickers, made on the device

- Date: 2026-12-15
- Status: accepted (owner, 2026-12-15: "ok go with your calls"; "sound stickers … should fall
  under stickers")
- Decided by: owner (the feature, the calls below) and agent (formats, encoder, bounds)
- Context: the owner asked for animated stickers, sound stickers and both together, made in the
  sticker maker from a video, a Live Photo or a GIF with the background cut out, with "any option
  they have" in the popular WhatsApp makers (WhatsApp's own maker, Sticker.ly, Animated Sticker
  Maker). D-0344 made still stickers only.
- Options considered and decisions:
  - **Format.** WhatsApp's: 512 × 512 animated WebP, at most 512 KiB, 10 s, 60 frames, 15 fps;
    frame delays clamped to 20–5000 ms (0–10 ms read as 100 ms, as browsers do). Lottie/TGS
    (Telegram) was rejected: a vector runtime on every platform for a format the makers can't
    produce from video. APNG was rejected: larger, and Android has no player for it.
  - **Encoder.** In pure Rust: `image-webp` 0.2.5's lossless and lossy VP8 frames, muxed by
    `sticker_motion` into VP8X/ANIM/ANMF (whole frames, no blending, looping). A ladder tries
    lossless, then lossy at falling quality and every 2nd, 3rd, 4th frame until it fits.
    libwebp was rejected (C, CVE-2023-4863 was in exactly this decoder); leaving the platforms to
    encode was rejected for the reason D-0344 gives. **Dependencies:** `image-webp = "=0.2.5"`
    (already in the tree under `image`, now named for its encoder) and the `image` crate's `gif`
    feature (`gif` and `weezl`, pure Rust) to import GIFs. APNG is read by `image`'s PNG decoder.
    The desktop adds `zip = "9.9.0"` (stored and Deflate entries only, through flate2's Rust
    backend; already in the tree under LiveKit's build) to import `.wastickers` and zip packs,
    read in memory within bounds and never written to disk.
  - **Received animations** are checked before any decoder sees them (`sticker_animation`: at most
    1024 px a side, 240 frames, 20 s); anything else is drawn as its emoji. iOS plays them with
    ImageIO, Android 9+ with `AnimatedImageDrawable`, Android 8 from frames the core decodes,
    the desktop with gpui after the check.
  - **Motion presets** for a still sticker (Bounce, Wiggle, Pulse, Spin, Shake, Float, Pop,
    Jelly): rendered by the core, frame 0 at rest, the whole loop inside the canvas.
  - **Sound** is a second file beside the artwork: AAC in MP4 (`audio/mp4`), at most 10 s and
    256 KiB, recorded at most 5 s. The core walks the MP4 within bounds (one sound track, AAC,
    no fragments, at most 1024 boxes, 10 deep) and blanks its metadata in place (`udta`, `meta`,
    `uuid`, XMP and ID3 boxes become `free`, creation times zeroed). Opus was rejected: iOS
    can't record it in MP4.
  - **Sound stickers are stickers** (owner). Any sticker may carry a sound; they live in sticker
    packs. The "Sound stickers" pack kind is no longer offered in the tray (packs of that kind
    already installed still open).
  - **Playback** (owner): sound never autoplays. It plays once on a tap, follows silent mode,
    plays one sound at a time and never during a call. An animation plays about 3 loops and rests
    on frame 1; a tap replays it; Reduce Motion or Low Power shows frame 1.
  - **Imports** (owner): a share-sheet target, `.wastickers`/zip, pasting a cut-out, batches of
    PNG and WebP, and Telegram `.tgs`/WebM files the user brings. Packs are never fetched from
    Telegram or Signal links. LINE and Kakao aren't supported. Frame-by-frame drawing waits for v2.
  - **Video cut-out** runs on the phone only (iOS Vision foreground masks; Android ML Kit Subject
    Segmentation, an exception to D-0176 for this feature: on device, model through Play
    services, nothing sent by it). The core receives RGBA frames with alpha.
  - **Sending.** Every sticker, from a pack or made here, now goes through the media queue (kept
    on this device, retried, the sender's copy kept). A pack sticker sent directly once arrived
    with no artwork on the receiving phone.
- Evidence: `crates/songbird-ffi/tests/sticker_packs.rs` on the compose stack
  (`animated_and_sound_stickers_travel_whole`: made from a clip, a sound checked and blanked,
  sent alone with its emoji and sound, favorited with both, published in a pack with the sound
  as its own object, added and sent back from the pack, art and sound whole on the receiver;
  the pack-sticker picture on both phones); unit tests in `app-core` (`sticker_motion`: frame
  bounds, rates, playback, the lossy fallback, GIF and WebP import, every motion at rest and in
  bounds, corrupted animations never panic; `sticker_sound`: a real recording checked and
  blanked, every bound, 2000 corrupted files never panic; `store::stickers`), `content` (pack
  sound items).
- Consequences: protocol: `StickerRef.sound = 7`, `PackItem.sound = 11`, `PackItem.duration_ms`
  (PROTOCOL §7.4). Store schema 16 gained sound columns. Owner step: a GIPHY production key and
  attribution before launch (the dev key goes through `deploy/dev-vps`, never the repository).
  Open: whether Chat scenes and Emoticon packs stay (nothing in the apps can make them).

## D-0344 — Stickers as easy as WhatsApp's: favorites, recents, packs made on the phone

- Date: 2026-12-15
- Status: accepted
- Decided by: owner (the feature, the two choices below) and agent (the rest)
- Context: the owner asked for WhatsApp-level stickers on iOS, Android and desktop ("best UI/UX
  across all things"), on par with the most popular sticker makers (Sticker.ly, WASticker), with
  no security weakness. Packs could be installed from a link (D-0083) but not made, kept as
  favorites, or synced. Design: `docs/reports/STICKERS-plan.md`.
- Options considered and decisions:
  - **A sticker travels alone** (owner, 2026-12-15). Signal's way, each sticker carrying its pack's
    key, lets anyone who receives one sticker open the whole pack, including stickers its owner
    would never send that person. WhatsApp's way: a sticker is kept on its own, and a pack is
    shared by its link. Chosen: WhatsApp's. A pack sticker goes with the all-zero pack ID and
    key, its emoji, description and artwork (PROTOCOL §7.4). The sender's own recents and
    favorites still know it by its pack.
  - **No emoji menu** (owner, 2026-12-15). The picker is Stickers | GIFs; emoji come from the
    system keyboard (desktop: the system emoji panel). The built-in "Songbird friends" pack is no
    longer a tray tab (it is emoji drawn large); built-in stickers still show when they arrive.
  - **Making stickers on the device.** Pictures are made into stickers by the core
    (`sticker_art::normalize`): bounded decoding, transparent margins trimmed, 512 × 512, lossless
    WebP. This needs a decoder and encoder: the `image` crate (PNG, JPEG, WebP features only,
    default features off) is added for it. Writing our own codecs was rejected. Leaving the
    platforms to encode was rejected too: each would produce different bytes and keep different
    metadata. Subject cut-out runs on the device only (iOS Vision; Android ML Kit Subject
    Segmentation through Play services, with manual tools where it is missing).
  - **Limits:** 1 to 60 stickers a pack made here, 1 to 3 emoji, 256-byte descriptions, 200
    favorites, 30 recents, 50 packs being made, 2 MiB of artwork kept per saved sticker (a
    hostile pack's objects may reach 16 MiB).
  - **Sync:** `p/<pack>` and `f/<pack>.<object>` records (PROTOCOL §10.2). Recents stay on each
    device; favorites of no pack too (the record store isn't for files). Packs installed before
    this change are written to `p/` on start.
  - **Pack cards** fetch the manifest and cover only (two objects), so a link someone sends can't
    make a phone download a whole pack before it is opened.
  - **Editing a shared pack** publishes a new version (new link, key and token); the old one
    stays for stickers already sent and can be deleted from the server with its token.
- Evidence: `crates/songbird-ffi/tests/sticker_packs.rs` on the compose stack (making,
  refusals, publishing, the card, the sheet, adding, favorites of every kind, sending back,
  stickers sent with no pack ID or key, a linked desktop syncing packs and favorites,
  republishing, deleting from the server); `tests/e2e/tests/gate_a2.rs` (no pack ID or key in a
  sent sticker); unit tests in `app-core` (`sticker_art`, `stickers`, `store::stickers`,
  including a store rewound past schema 16) and `session` (`sticker_shelf` records against
  hostile values).
- Consequences: owner steps: `apple-app-site-association` and `assetlinks.json` on songbird.chat
  for `https://songbird.chat/pack#…` links to open the apps (the `songbird://` scheme works
  without them). Later: `.songbirdpack` import, animated stickers made on the device, a catalog.

## D-0343 — Live scenes on the desktop: the system's player under GPUI, trimmed like an iPhone

- Date: 2026-12-17
- Status: built by the agent for macOS; Windows and Linux proposed below, not built.
- Decided by: agent
- Context: D-0340 made live scenes (short muted looping videos, 12 MiB and 15 s at most), but
  the desktop drew a still with "plays on your phones", and sent a picked video as it was: up
  to 12 MiB with its sound and metadata (where it was filmed among it), where the phones trim
  it to the picture of its first 15 s. The desktop ships on macOS, Windows and Linux (D-0190);
  GPUI has no video.
- Options considered:
  - Decoding: a bundled decoder (FFmpeg: LGPL or GPL, about 20 MB, H.264 and HEVC patent
    licensing falls on whoever ships it; openh264: H.264 only, and Cisco's patent cover only
    for Cisco's own binaries), all software decoding on the CPU, in-process, of videos other
    people send; or each system's framework (AVFoundation, Media Foundation, GStreamer), which
    decodes in hardware where it can, carries the system's codec licences and is already on
    the computer.
  - Drawing, on macOS: every frame as a GPUI image (a copy and a texture upload per frame,
    and the whole window redrawn 30 times a second); GPUI's `paint_surface` (no copy, but
    still a redraw per frame, and no opacity or rounded corners); or GPUI's native view, an
    `NSView` under the window's content, where `AVPlayerLayer` plays and Core Animation
    composites with no work from the app.
  - Trimming: the first 15 s (as both phones) or a chosen 15 s; re-encoded (iOS) or copied
    (Android).
- Evidence: gpui-fast 0.1.20 (`window/native_view.rs`): native views on macOS only, hidden
  whenever the element isn't painted, under everything painted after them, opaque to element
  opacity. On an Apple-silicon Mac (macOS 27.2), AVFoundation's own tests here: a 20 s
  rotated video with sound, a place and a title became 15 s of picture alone, upright, its
  sound, place and title gone; one too large even at 540p is refused. In the running app
  (development driver, `scene <file>`): a 40 s 1080p video with sound became an 8.4 MiB
  scene, set and shown in the chat; with the screen locked the player stayed paused (the
  window counts as covered); the trimmed copy was this account's alone and gone at the next
  launch. Seeing it move needs an unlocked screen: the owner's check.
- Decision:
  1. **macOS plays live scenes with AVFoundation in a native view**: `AVQueuePlayer` with
     `AVPlayerLooper`, muted, not keeping the display awake, in an `AVPlayerLayer` placed by
     the scene's frame inside a layer-backed `NSView` whose background is the chat's canvas
     (with its wallpaper tint) and whose video layer's opacity is the scene's strength. It
     plays only while shown: paused when GPUI hides the view (another chat or page), when the
     window is covered or minimised, and it is never made under Reduce Motion (the app's or
     the system's) or Low Power Mode, which show the first frame as a still (both watched, so
     a change redraws at once). The view takes neither mouse nor keyboard.
  2. **A video from the computer is trimmed as on an iPhone**: AVFoundation's export of the
     picture of its first 15 s as H.264 MPEG-4, with no sound and no metadata, at 1080p, or
     720p or 540p when that is what fits in 12 MiB. Its first frame is the still and gives
     its size; the framing editor plays it and frames it like a picture.
  3. **Windows and Linux** keep the theme behind a live scene and don't make one (a video is
     refused rather than sent with its sound and metadata) until their players are built.
     Proposed: Media Foundation's source reader (Windows) and GStreamer's `decodebin` into an
     `appsink` (Linux, the library dynamically linked), both scaling to the shown size in
     BGRA; frames paced on a thread and drawn as GPUI images, redrawing only that window at
     30 fps at most and pausing when a redraw doesn't paint the scene; trimmed by copying the
     picture track's first 15 s, as Android does.
  4. The video's file is written for the player among the files written for the system
     (`opened/scenes`, readable by this account only), which the next launch removes.
- Consequences:
  - On macOS a live scene costs what it costs on an iPhone: hardware decoding and the
    system's compositing; the window isn't redrawn while it plays. While a native view shows,
    GPUI's Metal layer isn't opaque, which costs the window server a little.
  - A live scene from someone else reaches AVFoundation's decoder, as on the phones.
  - Windows and Linux players are the open part, with the cost of a redraw per frame there.

## D-0342 — The iPhone's notification extension opens the message itself (GAP-4)

- Date: 2026-12-17
- Status: built by the agent (the owner's bar: Proton-level care); the owner's phones still to
  verify it (APNs on a device, `docs/reports/GAP-4-ios-notify.md`). Supersedes D-0314's "the store
  lives outside the app group".
- Decided by: agent
- Context: a push says nothing (D-0036). Since D-0327 a put-away iPhone goes offline, so a
  message wakes it with a push, but the extension could only say "Songbird / New message", and
  nothing on the phone took the message: D-0340 queues the Delivered receipt, yet a frozen app
  can't send it. Taking the message means opening the store from a second process. D-0314 moved
  the store out of the app group because iOS kills an app suspended holding a lock on a file in a
  shared container (`0xdead10cc`), and SQLCipher in WAL mode holds one while open. An unfinished
  attempt of 2026-12-12 (never merged) was reviewed and taken as the starting point.
- Options considered:
  - The extension asks the app. Rejected: the app is frozen or not running when the push comes;
    that's the case to cover.
  - Both processes open the store at once (SQLCipher's plaintext header lets iOS's SQLite
    exemption apply). Rejected: each core holds the ratchets, sequence numbers and outbox in
    memory; SQLite would keep the file sound while the two overwrote each other's state (a
    ratchet stepped twice, a message lost).
  - A second, smaller store for the extension. Rejected: a message's keys are the session's own;
    two copies of a ratchet diverge.
  - **One core at a time on one store, in the app group, taking turns under a lock across the
    processes; the app stops its core before it can be suspended.** Chosen.
- Decision:
  - **The store** (vault, SQLCipher store, WAL) lives in `Songbird/` in the app group's
    container, excluded from backups. An install's store moves there from Application Support
    once, as one rename, before the core opens it; if that fails the old place stays in use and
    the next launch tries again (the extension then shows "New message" as before).
  - **The lock** (`crates/session/src/storelock.rs`): an exclusive `flock` on `songbird.lock`
    beside the store, taken before the vault is read and released only after the store is closed
    (the messenger's thread holds it to its end; `Core::stop` ends that thread after the job
    running and waits for it). The system drops it with a process that dies, so a killed
    extension or app never strands the store. The app's core waits for it as long as it takes; a
    headless core waits 3 s, then yields. It also keeps a second core in one process off a store
    an earlier one hasn't closed.
  - **One delivery connection per device**: only the core holding the lock connects, so the
    app's and the extension's never fight over the device's session (invariant 4).
  - **The app hands the store over when put away**: 2 s after going to the background (D-0327's
    grace), the app stops its core (the connection closes cleanly with its last ACK, then the
    store) and only then ends its background task, so it is never frozen holding the lock. A
    call, a live location, a ring waiting for its call (PushKit) or a backup (scheduled or "Back
    up now") holds the core; when the last ends away, it hands the store over. Coming back, the
    app starts its core again once the old one has closed, and tells an extension mid-pass to
    finish now (a Darwin notification).
  - **The pass** (`crates/session/src/pass.rs`, songbird-ffi `NotificationPass`): a core started
    with `Config::headless` takes the lock, connects as the device, sends the Delivered receipts
    an earlier run left queued (D-0340), stores what waits, and lets the app's own notice rules
    decide each notice (`notify.rs`: hidden content, the app lock, a locked chat, muted and
    archived chats). It ends when nothing has come for 0.8 s after connecting, at its budget
    (20 s of iOS's 30) or when cut; waits for the notices being decided; sends the receipts for
    what came; closes the connection cleanly; fetches the photos of the senders it may name; and
    stops, releasing the store, before the extension shows anything. A headless core makes
    nothing where the app kept no vault, and starts no presence, records sync, publishing,
    scheduled jobs, profile fetches, downloads, outbox or key refill. A scene set for both that
    it takes is kept for the app to install (`defer_scene`): a live scene's video could pass the
    extension's memory.
  - **What shows**: each notice is a communication notification drawn as the app draws it (the
    sender's photo; a group's photo with the sender's on its corner), only when the core named
    the sender. With more than one, the push's own notice carries the oldest, quietly, and the
    rest are added after it, the newest ringing. With nothing to show (a muted chat, or the app
    took the message first) the push can't be dropped without Apple's filtering entitlement: it
    shows quietly what its slot already showed, or the generic text. When the pass can't run (the
    app has the store, no account, no network) the mirrored preferences decide, as before.
  - **The vault key** stays in the Keychain item it was in, now named by its access group
    (`<team>.chat.songbird.app`, the app's own id, which held it already); the extension lists
    the same group and never makes a key.
  - **A read chat takes its notices back** on iOS, read here or on another device, whenever the
    chat list changes (a missed call stays).
  - The extension links the core without `-ObjC`, so libwebrtc's Objective-C isn't loaded into it.
  - Logs: the extension logs counts, times and memory only; a failure's reason stays private in
    the system log (invariant 6).
- Security: nothing new reaches the server or Apple. The server sees one more short connection
  by the device, as a reconnect. On the phone, the store is readable by Songbird's own signed
  extension, through the same two keys as before. THREAT_MODEL §3.29 has the rows.
- Evidence: `storelock` tests (two open file descriptions; a child process holding the lock,
  then killed); `a_headless_core_makes_nothing_where_the_app_kept_no_vault`,
  `a_headless_core_yields_while_the_app_has_the_store_and_gets_it_once_stopped`,
  `the_app_waits_for_a_pass_to_let_go` (`core.rs`); `pass` tests; `deferred_scenes_round_trip_…`
  (app-core); `a_pass_shows_who_wrote_and_what_and_the_sender_sees_delivered`
  (`crates/songbird-ffi/tests/notification_pass.rs`, on the compose stack, green on 2026-12-17
  once no other run held the shared Iggy; 22 s). The
  iOS app and the extension build for the simulator and the device (Debug, unsigned).
- Consequences: a message to a put-away or locked iPhone should show who wrote, what and their
  photo, and the sender see Delivered within seconds of the push, Songbird not opened: the
  owner's phones verify it (the list in the report). Coming back to the app starts its core
  again (a moment; the screens stay). Known limits: a call offer a pass happens to take shows as
  an "Incoming call" notice, not CallKit's ring; a muted chat's push still shows a quiet notice
  until Apple grants the filtering entitlement (an owner request); a pass killed by iOS
  mid-way leaves what it stored, and what it didn't acknowledge comes again to the next core
  (stored once). Android is unchanged: the push wakes the app's own core there (D-0328).

## D-0341 — Group receipts travel inside the group, sealed to the author

- Date: 2026-12-17
- Status: built by the agent at the owner's request ("sent never becomes delivered when the
  other app is closed", 2026-12-16), after D-0340 fixed direct chats. The owner's phones still
  to try it. Report: `docs/reports/group-receipts-2026-12-17.md`.
- Decided by: agent, under the owner's bar (no worse than Signal; less metadata than Signal)
- Context:
  - Groups sent no receipts at all. A group message was saved without one; a group's read
    receipt was addressed to the group's id as if it were an account, and failed. Group ticks
    stayed at one, and Message info listed everyone under "Not delivered yet".
  - Signal and WhatsApp send a group member's receipts pairwise to the message's author;
    WhatsApp shows two ticks once every member has it, blue once every member read it, and
    "Read by" and "Delivered to" in Message info (faq.whatsapp.com/665923838265756).
  - Pairwise receipts name the author to the server: a sealed group message fans out, and
    seconds later every member's receipt converges on one account. Brigham and Hopper show the
    attack on Signal's sealed-sender groups ("No safety in numbers", arXiv 2305.09799).
    D-0331 hides which member writes to a group; pairwise receipts would undo it for every
    message that gets them.
- Options considered:
  - **Pairwise to the author, sealed (Signal).** Cheapest (one receipt per author device),
    and the server learns who wrote each message. Rejected.
  - **Pairwise, delayed and jittered.** Still converges on the author; a quiet group gives it
    away within a few messages. Rejected.
  - **Into the group, in the clear to members.** The server learns nothing new, but any member's
    modified app would read who read what, including members whose read receipts are off.
  - **Into the group, each author's part sealed to their devices.** Chosen.
- Decision:
  1. **A member's receipts are one group message** (`GroupReceipt`, content field 19): sent
     sealed under the group access key (D-0331), silent (no wake-up), through the group like any
     message. The server sees a group message from some member, never whose messages it answers.
  2. **Each author's part is sealed to that author's devices in the group**: a one-time X25519
     key per message; per device `HKDF(X25519(ephemeral, device identity key), "songbird.v1/
     group-receipt" | group | sender | device | ephemeral)` and ChaCha20-Poly1305. The sender
     comes from MLS, and the key is bound to it, so one member can't pass another's part off as
     theirs. Other members see that a receipt went, which they could learn by posting anything
     themselves.
  3. **Kept until sent** (as D-0340): queued in the store as the message is saved, read or
     played; sent 250 ms after a delivery (a backlog's go together, one message per group),
     on connecting and each minute. A network failure keeps them; a group this device left
     drops them.
  4. **Ticks wait for the audience**: the members when it was sent (`audiences`, store schema
     18), less anyone who has left; nobody who joined later. Two ticks once each has a device
     that saved it; blue once each read it.
  5. **Groups of up to 32 people only.** Every receipt fans out to every member device: in a
     group of n people with d devices each, a message's delivered receipts are about
     (n − 1)·d·n·d envelopes against (n − 1)·d·d pairwise, n times more. For 8 people on 1.5
     devices that is 126 against 16; for 32 people, about 2,200 against 70. Above 32 people,
     and in channels, none are sent (`songbird_groups::tiers` no longer asks large groups'
     primaries for delivered receipts). Message info says so; the tick stays at one.
  6. A 1:1 receipt now moves only a message in the sender's own chat.
- Consequences:
  - PROTOCOL §5.6 and §6.10's tiers; THREAT_MODEL §3.18.
  - `GroupInfo.receipts` (and the FFI's `GroupDetails.receipts`) tells the apps whether a group
    sends receipts.
  - Group receipt traffic is n times pairwise. Revisit the 32-person bound with load numbers
    from testers; pairwise receipts for large groups remain possible if the owner accepts that
    the server then learns who wrote.
  - Receipts have no forward secrecy against a later theft of the author device's identity key
    (static-ephemeral). They carry message ids and times only.

## D-0340 — Chat scenes for both or for one, live scenes, and backups that can be stopped

- Date: 2026-12-16
- Status: built by the agent at the owner's request ("see how others do it and user reception",
  2026-12-16); the owner's phones still to try it. Report: `docs/reports/owner-bugs-2026-12-16.md`.
- Decided by: agent
- Context:
  - The owner's bugs: scene packs couldn't take more pictures and only their first showed; no
    scene from a photo, no choice of framing; delivered receipts and notifications with the app
    closed; a linked tablet without names; blank chats; no long-press preview; backups that
    couldn't be restored after deleting the app or run by hand; a spurious settings banner.
  - The owner asked whether a scene changed in a chat should change for the other person too, and
    for live scenes from videos.
  - Others: iOS 26 Messages sets a conversation's background for everyone, with no way to keep
    your own, and users complain (discussions.apple.com/thread/256138974, /256144414;
    forums.macrumors.com/threads/add-custom-backgrounds-to-messages-in-ios-26.2461316).
    Telegram asks "for me" or "for both" (core.telegram.org/method/messages.setChatWallPaper),
    shows a line in the chat, and lets the other person go back to their own; its moving
    backgrounds are gradients, not videos. WhatsApp's are per person only.
- Options considered:
  - Scenes: always personal (WhatsApp); always shared (iOS 26); the sender chooses, the receiver
    can revert (Telegram).
  - Live scenes: none; animated gradients only; short muted videos.
  - A stuck backup: a watchdog on progress; a stop the platform calls when it takes the time away.
- Decision:
  1. **For both or just for you**, in direct chats only (groups stay personal): a `SceneChange`
     (content field 25: pack id and key, picture, frame) tells the other phone, which installs
     the pack, shows the scene, keeps its own aside and offers **Use my own**. Never from a
     message request. "No scene" asks again only when the scene was shared.
  2. **A scene is a pack, a picture in it and a frame** (focus point, zoom 100–500 %,
     visibility). A photo becomes a one-picture pack of one's own. Editing one's pack makes a
     new version and moves the chats over (packs stay immutable). Installed scene packs sync to
     one's devices (`sp/` records).
  3. **Live scenes are short muted videos**: MP4 or QuickTime, 12 MiB and 15 s at most, picture
     only, looped, still under Reduce Motion or Low Power. The desktop shows the still.
  4. **Backups can be stopped**: each run is its own task; `stop_backup` ends it (the last
     backup stays whole), called by iOS's expiration handlers and Android's `onStopJob`. A
     restore on a device with no account looks on Songbird's servers.
- Consequences:
  - A scene set for both reveals nothing new to the server: it is an ordinary sealed message.
    The receiver's phone fetches a pack it didn't ask for, as it does for a sticker.
  - Desktop live scenes wait for video playback in GPUI.
  - Revisit the 12 MiB / 15 s limits if testers find them short.
## D-0334 — Android testers through Google Play internal testing, on a personal account for now

- Date: 2026-12-16
- Status: accepted by the owner (2026-12-16: Play internal testing, a personal developer account
  now, an organization account before launch)
- Decided by: owner; key arrangement on the agent's recommendation
- Context: a tester installing the Firebase App Distribution build (D-0328) met Android's
  "unknown app" and Play Protect warnings, which stop most people. Play's internal testing
  installs from the Play Store with no warnings, takes up to 100 testers by email list or link,
  and has no review. Play Billing's test purchases (D-0178) also need a Play track.
- Options considered:
  - **Account:** organization (needs a company with a D-U-N-S number, takes days) versus personal
    (an ID check, the same day). Personal now: internal testing publishes nothing, so nothing
    personal is shown publicly. An account's type and owning Google account can't change, so the
    organization account comes later as a new account, and the app moves to it by Play's app
    transfer (package, signing key, testers and users move with it). A personal account must run
    a closed test (12 testers, 14 days) before production; the organization account won't.
  - **App signing key:** Google generates it, versus Play holds the existing release key
    (D-0328) uploaded through Play's PEPK tool. The existing key: builds from Play, Firebase and a
    plain APK carry one signature, so phones move between them without uninstalling (and losing
    chats), and the app can still ship outside Play. Google's own key would also have come with a post-quantum signing key
    (beta, 2026-12); this setup gives that up for now, to be revisited when Android verifies such
    signatures and Play offers them for uploaded keys.
  - **Upload key:** the release key itself, versus a separate one. A separate one (PKCS#12, RSA
    4096, alias `upload`, to 2054, at `~/.songbird-secrets/songbird-android-upload.jks`, its
    random password in the Keychain): if it leaks, Play resets it and the app's identity is
    untouched; the release key is needed only for builds outside Play.
- Decision: Play internal testing on a personal account; Play App Signing with the existing
  release key; a separate upload key; Android App Bundles (`bundleRelease`) for Play, APKs stay
  for Firebase. `versionCode` 3 is the first Play build, and one counter serves both channels.
  Upload-key certificate SHA-256 `78:EF:FE:31:AC:54:FC:9E:C2:68:43:AF:21:5B:D2:E3:82:3E:D9:CE:E8:9B:08:19:F5:C3:20:78:48:80:FB:D6`.
- Consequences: the owner backs up the upload key and its password as well. Uploads are by hand
  in the Console for now; automating them (a Play Developer API service account) waits until the
  organization account exists. Runbook: `docs/RUNBOOKS/android-testers.md`.

## D-0333 — Less metadata than Signal: what the Signal audit found, checked against Songbird

- Date: 2026-12-16
- Status: accepted. M1 approved by the owner on 2026-12-16 with its threat-model §1 changes, and
  **built** (report `MDH-M1.md`, branch `metadata-m1`), its gate **approved by the owner on
  2026-12-16** ("Approve the gate"); M2 after
  native-app parity; M3's plan **approved by the owner on 2026-12-16** ("Approve the plan"),
  built after M2; the relay dropped
- Decided by: owner ("i think we can surpass signal too"; "Drop M3"; "approve M1, M2 after
  parity. we nned to have the best cha tproduct in the world"); design by agent
- Context:
  - Nadim Kobeissi's source review of Signal's server, iOS app and libsignal ("Beyond Two
    Timestamps", IACR ePrint 2026/3262, reported by CyberInsider on 2026-12-15) found that
    Signal holds more metadata than its "two timestamps" claim. The findings:
    1. account records hold far more than two timestamps;
    2. unsalted, cheap username hashes (about 39 µs a guess on one M4 core);
    3. registration times kept to the second by a rate limiter;
    4. push-token update times that show iOS app launches to the millisecond;
    5. a permanent phone-number-to-ID table;
    6. deletion commands that default to dry runs;
    7. sealed sends on the same iOS connection as a weekly key-transparency check that names
       the account;
    8. matching timestamps on linked-device sync messages, automatic delivery receipts, and
       plaintext recipients in group and Story sends;
    9. a WebSocket request logger, on by default, that can record IPs with account
       identifiers.
  - Checked against Songbird's code and `THREAT_MODEL.md` §1 on 2026-12-16 (source review, like
    the audit; nothing measured):
    - **Already ahead:** 5 does not apply (no phone numbers anywhere); 9 is ruled out by
      invariant 6; paid levels (1) exist only for accounts not on Free and are deleted on their
      last day.
    - **Same weakness as Signal:**
      - 2: D-0049's `hash = s·G` has no key. The threat model says so: "Anyone who guesses a
        username can compute its hash", so a copy of the database or a backup is enough to
        test guesses offline.
      - 3: `account.at`, `device.at` and `passkey.at` hold creation times to the millisecond
        for the life of the row.
    - **Where the code and the threat model disagree** (the threat model must win):
      - `push_token.at` (`crates/accounts/src/push_store.rs`) is set to `time::now()` at every
        registration, and the app registers at every start. That is Signal's finding 4. §1's
        push row lists no time, and nothing reads the field.
      - `account.last_seen` (`Registry::touch`) is written at most once a day, at full
        precision, so it records the first use of each day. §1 says "a day's precision".
    - **Behind Signal:**
      - 7 is worse here: sealed sends exist on the server (D-0054) but are off by default, and
        `app-core` never calls `/v1/messages/sealed`. Every 1:1 send is signed by the device,
        so the server sees sender and recipient (in memory only, never stored). Key-transparency
        reads (`/v1/kt/*`, `crates/app-core/src/kt.rs`) go through `Net::api`, a signed request
        that names the device.
      - Part of 8 is worse too: the MLS roster in `grp` names every member device ("Anyone with
        the registry can tell which devices share a group"). Signal's server sees group
        membership only as encrypted entries (zkgroup).
    - **Not yet checked:** that every sweep runs by default with no dry-run switch (6).
- Options considered:
  - Fix only what disagrees with the threat model: cheap, but leaves Songbird behind Signal on
    7 and 8.
  - Match Signal (sealed sender on, nothing else): we'd still have the bug the audit found, the
    shared connection.
  - Go past Signal: unlinkable sealed traffic on its own connection, with group rosters of
    pseudonyms. Chosen, in milestones, so the cheap fixes land first.
  - Also hide IP addresses from Songbird with an Oblivious HTTP relay (RFC 9458) run by an
    independent EU operator. **Dropped by the owner on 2026-12-16** ("Drop M3"), for these
    reasons:
    - OHTTP carries single requests and answers, not the signed WebSocket that receives
      messages, so the server would still see each account's IP on that connection. It would
      hide the IP only on the sealed connection, not "from Songbird".
    - IPs are already held in memory only and never logged, so the gain is limited to a
      compromised server or an order to start logging a user (Proton, 2021).
    - Registration, proof-of-work, username lookup and sealed-send limits count per IP range.
      Behind a relay every user shares the relay's addresses, so each would need redesigning.
    - An outside operator in every request: cost, latency, and a degraded mode to run.
    - Users who want to hide their IP already use a VPN or Tor. If they ask for more, a "connect
      through a proxy" setting (as Signal has) is the smaller answer.
    - Songbird never takes a user's country from the IP address: the age of consent is chosen
      on the child's device (§5), and payment country comes from Apple, Google or Mollie.
      Should a country ever be needed, it comes from the device's region or the store's, not the
      IP.
- Decision:
  1. **M1: make the stored data match the threat model** (server only, small):
     - drop `push_token.at` (writes and schema) in both databases; the deletion check keeps
       working on `sealed`;
     - store `last_seen` as the UTC day (`time::floor(time::now(), 1d)`);
     - store `account.at`, `device.at` and `passkey.at` as the UTC day; nothing needs more;
     - **as built:** the schema enforces each day (`VALUE time::floor($value, 1d)`), and
       `ent.at`, already floored by every query, is enforced the same way. `device.at` was never
       in §1; the device-list row now names it, at day precision;
     - **a schema guard in CI:** a test reads every `DEFINE FIELD` in every SurrealDB schema
       and fails on any field missing from a checked-in list (`docs/server-fields.toml`). Each
       entry names its §1 row and, for times, its precision. A new field then needs a §1 row
       and the owner, and the code and the threat model can't drift apart again;
     - a test that every sweep, deletion and expiry job runs by default and has no dry-run
       setting (finding 6).
  2. **M1: keyed username hashes.** Store and look up `k·hash`, where `k` is a Ristretto
     scalar from the secrets store (like the PIN pepper; never in the database or backups).
     Clients and poksho proofs are unchanged: the server checks the proof of `hash = s·G`, then
     multiplies. Rotation multiplies every row by `k'·k⁻¹`, with no client involved. A database
     or backup copy can no longer test guesses. The operator still can, one lookup at a time,
     and the threat model says so.
     - **As built** (corrected while building M1): `k` is derived from `[api.usernames] secret`
       (HKDF, info `username-store-key`), like the pepper, so there is no new secret. Rotation
       is not built: rotating that secret already invalidates username keys.
     - The plain hash had a second copy: `account.kt_v3`, the directory's last published value.
       The directory now publishes a per-account commitment `HMAC(salt, hash)`, computed while
       a claim is in hand, and the account keeps only that. Clients can still verify it.
     - So the promise above holds for the username rows only. The directory's commitments are
       salted per account, and the salt is in the database, so a copy can test a guess against
       one account at a time, though not against all at once (Signal's table allows that).
     - `curve25519-dalek`'s `zeroize` feature is enabled in `songbird-keys` to wipe `k` on drop.
       It adds no crate (`zeroize` is already in the workspace).
  3. **M2: sealed by default, on its own connection** (`app-core` and the server; the native
     apps of D-0190 get it through the core):
     - 1:1 messages, receipts, typing, presence and nudges go sealed whenever the recipient's
       access key is known. Signed sends are kept for MLS commits, message requests and the
       first message to someone who hasn't shared a profile key;
     - **an anonymous transport:** a separate TLS connection that never carries a signed
       request, never resumes a session from the signed connection, shares no HTTP/2 pool,
       and sends no cookies or device headers. It reconnects on a random schedule, not at app
       start or at the same moments as the signed connection;
     - key-transparency reads (`/v1/kt/keys`, `/roots`, `/audit` and lookups) move to it and run
       at random times, never right after the app starts;
     - receipts and linked-device sync messages are batched and sent with random delays (finding
       8), so their times don't line up;
     - Prompt 12's check of sealed sender, then `[api.profiles] sealed_sender = true` in every
       environment.
  4. **M3: group rosters of pseudonyms, plan only.** Each device gets a different pseudonym
     and mailbox capability per group. MLS leaf credentials carry the pseudonym, not the device
     ID, and fan-out goes through capabilities, so the registry no longer links groups to
     devices. The plan weighs this against Signal-style anonymous credentials and against
     what the server must still check (commit authorization, roles, D-0065 to D-0067). Built
     only once the owner approves the plan.
     - **Planned** (`docs/reports/MDH-M3-plan.md`, 2026-12-16): the pseudonyms alone would not
       hide membership (KeyPackage fetches, fan-out and public external commits re-link them),
       and zkgroup is AGPL. The plan instead encrypts handshakes, so the server keeps no
       tree. Group logs are read by per-epoch capability, roles are checked by per-epoch role
       keys, Welcomes go as sealed 1:1 sends, and members prune by leaf lifetime. It is built
       after M2, whose anonymous connection it needs. **Approved by the owner on 2026-12-16**
       ("Approve the plan"), with all five of its decisions as recommended.
  5. **M4: publish what can be handed over.** The site gets a page generated from `THREAT_MODEL.md`
     §1 (and `server-fields.toml`): every field, why it is kept, and for how long. We then
     invite an outside source review against that page.
- Owner's answers (2026-12-16):
  1. M1's changes to §1 are approved: the push rows unchanged (and the code made to match them),
     stored times to the day, the keyed username hash.
  2. M2 comes after the native apps reach parity (D-0190, M6), so it is built once, in the core
     the native apps share.
- Consequences:
  - Each milestone has its own report and gate, as usual (`docs/reports/MDH-<gate>.md`).
  - M2 adds a second connection per device. Its battery and data cost is measured before the
    gate.
  - The server keeps seeing source IPs, in memory only, as §1 says; the per-IP-range limits stay.
  - M3 may change the group protocol (PROTOCOL §5), so it waits for its own plan.

## D-0332 — Sealed sends: a short-lived connection, sealed typing, and a sender who can see and insist

- Date: 2026-12-14
- Status: built by the agent at the owner's request ("do it as if you were a top Proton
  engineer", 2026-12-14), after comparing Signal, WhatsApp and Threema. Nudges stay identified
  pending the owner (see 5). The per-group typing budget is a third new "server may see" record,
  awaiting the owner with the two of D-0331.
- Decided by: agent
- Context:
  - D-0330 put every sealed send on a new connection: two extra round trips (TCP, TLS) per
    message, before the sent tick.
  - The app falls back to an identified send on any refusal and never says so (accepted residual,
    D-0330): a server that refuses on purpose turns sealed sender off unseen.
  - Typing indicators (1:1 and group) and nudges still go over the device's signed WebSocket.
    Typing tells the server who is writing to whom, and in a group it names the sender of the
    sealed message that follows a second later.
  - Signal: sealed sends on one unauthenticated WebSocket for the whole session; silent fallback;
    typing sent sealed. WhatsApp and Threema don't hide senders at all.
- Decision:
  1. **A burst connection** (`crates/session/src/http.rs`, `Request::burst`): sealed message
     sends reuse one unlinked connection while they keep coming. It is closed after 8 s without a
     send (below the api's 10 s header timeout), at 60 s of age, on a network change, and when
     the app goes to the background; TLS resumption stays off; only one is kept; nothing else
     ever uses it, not even presence (periodic batches would keep it alive and tie presence to
     messages). Through the proxy every send still gets its own connection.
     Sends of one burst are tied to each other on that connection; they already were, by address
     and time, except behind the proxy or Tor, where nothing is reused. Signal ties a whole
     session's sealed sends together.
  2. **Typing goes sealed.** 1:1: in the presence batch (`PUT /v1/ephemeral/sealed`) under the
     contact's access key. Groups: the same endpoint, body version 2, naming the group and its
     epoch under the group access key (D-0331); the server checks them as for a sealed group
     message, keeps only roster devices and answers 204 whatever happened (D-0108). A chat with
     no key, a channel, or a group with a change in flight types identified, unless sealed-only.
  3. **Every message records how it went**: sealed, or identified and why (a message request, a
     channel, sealed sender off on the server, refused by the server, a group change in flight).
     Message info shows it.
  4. **Refusals the server can't explain are counted.** 1:1: a refused sealed send is followed by
     a profile fetch only when the message goes identified anyway (it reveals nothing more then);
     if the contact's current profile opens with the key the access key came from, the server
     contradicted itself. Groups: if `/v1/groups/access` shows the group at this device's epoch
     with this device's hash, likewise. Three such refusals in a chat within a day put a notice in
     that chat, at most once a week: the server refused sealed delivery, so it could see the
     messages came from this account.
  5. **"Only send sealed"**, a synced setting, off by default. On: nothing that would name this
     account to a recipient is sent identified. A refused message fails with its reason (tap to
     retry); a message request, a channel post or a nudge can't be sent and the app says why;
     typing without a key isn't sent; 1:1 refusals are not followed by a profile fetch. Sends to
     this account's own devices are unaffected (the server knows them). Signal has no such mode.
     Nudges stay identified otherwise: sealing them replaces the per-pair abuse budget (D-0108)
     with a per-recipient one, the owner's decision.
  6. **A server error is not a refusal**: a 5xx or an unreadable answer leaves the message in the
     outbox to go sealed again; only 401 (refused) and 404 or another 4xx (off) send it
     identified. In strict mode neither refusal check runs (each is a signed request whose
     timing names the sender), so a group's wrong hash heals only at the next commit of any
     member, and a group message waits while this device's own commit is in flight.
- Found while building it: a send the server refused never showed as failed. The store only
  let a status move forward and Failed sorts below Sending, so `advance(Failed)` did nothing and
  such messages stayed "Sending" for good. Sending may now become Failed; the store test checks
  it for real.
- Consequences:
  - PROTOCOL §4.8 and §10.5 (the version 2 batch), THREAT_MODEL §3.14 and §6.
  - Store schema 17: `messages.sent_as`, `sealed_refusals`.
  - The P12 ProVerif model covers typing.

## D-0331 — Group members write sealed: a group access key per MLS epoch

- Date: 2026-12-14
- Status: built and tested by the agent at the owner's request ("ok do that for groups too",
  2026-12-14; "I don't want to fall behind Signal in security and speed"). Switching it on in
  the test environment rides on `[api.profiles] sealed_sender` (D-0330). Prompt 12's ProVerif
  model of sender anonymity is still owed and now covers groups too.
- Decided by: agent, under the owner's bar (no worse than Signal)
- Context:
  - After D-0330 every group message, call signal and title still went over the device's signed
    connection: the server saw which member wrote to which group, and when.
  - The send path authorized a group message by its device's place in the roster (D-0067), the
    one thing a sealed send hides.
  - The server already knows each group's roster (it orders commits, D-0066); it cannot read
    any MLS secret.
- Options considered:
  - **Signal's group send endorsements** (zkgroup): the server issues each member a credential
    per recipient, renewed about daily; a send proves possession of a combined endorsement for
    its recipients in zero knowledge. Built for a server that does not know group membership.
    Rejected for ours: it costs a zero-knowledge verification per send (hundreds of
    microseconds of curve arithmetic) and new cryptography, and a removed member keeps sending
    until the credential expires (up to a day).
  - **Anonymous tokens** (`crates/tokens`, RFC 9497 POPRF): a batch per member per group,
    one spent per send, nullifiers stored. Keeps a per-member rate limit, but adds issuance,
    a nullifier write per send and the same removal window as tokens left unspent.
  - **A key per MLS epoch.** Chosen.
- Decision:
  1. **The key.** Every member derives the group access key, 16 bytes, from MLS's exporter
     (`songbird group access v1`, the group ID as context) at the group's epoch. Only that
     epoch's members can; a removed member never gets the next one.
  2. **The server keeps its SHA-256, per epoch** (`grp.access`). The member that makes an
     epoch sends it: `POST /v1/groups`, `/commit` and `/join` take body version 2, ending with
     the hash, written in the commit's own transaction. A commit without one (version 1, older
     apps) leaves the new epoch without a key; the previous epoch's never carries over.
  3. **A sealed group send** is `PUT /v1/messages/sealed` with the group's flag, the shared MLS
     body, and the key in `unidentified-access-key`, on an unlinked connection (D-0330). The api
     refuses it with one answer (401) unless the message's epoch is the group's and the key's
     hash matches in constant time; then a budget per group, besides the per-range one. The send
     path requires the epoch again (it may have moved since) and refuses channels (their rate
     class needs the poster), then fans out to every member device.
  4. **Roles stay with the recipients.** A key proves membership, not a role. In a group where
     only admins send, recipients already drop a member's message (D-0070), as Signal's apps do,
     so those sends go sealed too. Channels stay identified.
  5. **The sender's own device gets the message too**: the server cannot tell which device sent
     it, and leaving it out would name it. OpenMLS hands it back as its own message, dropped.
     One extra envelope per send.
  6. **Fallback**: no key at that epoch, a stale epoch, a channel, sealed sender off, or any
     refusal sends it identified with the same idempotency key (nothing was stored).
  7. **Self-healing.** A member whose sealed send was refused asks `POST /v1/groups/access`
     (members only) for the epoch and stored hash, once per epoch. At its own epoch, a missing
     or different hash is replaced by an empty commit carrying the right one. This also gives
     groups made before this decision their first key.
- Against Signal:
  - Ahead: a removed member is cut off at the removal's epoch, not after a day; the check is
    one SHA-256 and a comparison; one ciphertext per group send, not one per recipient.
  - Even: the server learns "a member of this group wrote", not which; no per-sender limit on
    sealed sends; admin-only groups seal, recipients enforce the role.
  - Different: a member can store a wrong hash, which Signal's server-issued credentials rule
    out. Its effect is one epoch of identified sends until the next refused member commits the
    right one; the committer is named to every member by MLS and can be removed.
  - Channels stay identified (Signal has none).
- Evidence (macOS, `rustc 1.99.1`, compose stack):
  - `crates/send`: `sealed_group_messages_need_the_current_epoch_and_reach_every_member`
    (every member, the sender's device too; the previous epoch refused; admin-only accepted;
    a channel refused; nothing refused stored).
  - `services/api`: the report verdict for a sealed group stamp (unattested, group).
  - `tests/e2e` A2: `group_members_write_sealed_and_a_wrong_key_hash_heals` (sealed both ways
    with the right authors; no copy of one's own message; a poisoned hash refused, the message
    sent identified, an empty commit with the right hash, sealed again); the whole gate (33),
    `gate_p05` (14) and `send_api` (9) pass, three runs in a row.
- Consequences:
  - THREAT_MODEL §3.14 and §6, PROTOCOL §4.8, §6.2, §6.3, §6.5 and §6.8.
  - The P12 ProVerif model covers both sealed lanes.

## D-0330 — Contacts write sealed: chat messages, receipts and call signals, on unlinked connections

- Date: 2026-12-14
- Status: built and tested by the agent at the owner's request ("Yes, start it", 2026-12-14).
  Switching it on in the test environment and in production waits for the owner. Prompt 12's
  ProVerif model of sender anonymity (P12-plan M2) is still owed.
- Decided by: agent
- Context:
  - D-0054 built sealed sends on the server and kept them off until verified. Nothing in the
    apps used them for messages: every 1:1 message, receipt and call signal went over the
    device's signed delivery connection, so the server saw who wrote to whom.
  - Presence, the one thing sent sealed (D-0104), went on the core's kept HTTP connections,
    the same ones as the device's signed requests. rustls also resumes TLS sessions by default,
    so even a new connection carried a ticket from an old one. Either one ties a "sealed" batch
    to its device. `unlinked_requests_share_no_connection_and_resume_no_session` shows the
    resumption happening on an ordinary connection.
  - The apps never used the sender certificate. Envelopes already carry the sender inside the
    sealed layer, and the recipient checks that claim against the sender's signed device list
    (key transparency, D-0168) and the session, which refuses any other identity.
- Options considered:
  - Signal's design: a certificate from the server inside each envelope. Not needed: the signed
    device list already proves the sender without any key held by the server.
  - A sealed lane on the delivery WebSocket. Rejected: that connection is authenticated by the
    device, which is exactly what must not be seen.
  - **HTTP sends on unlinked connections.** Chosen.
- Decision:
  1. **Unlinked requests** (`crates/session/src/http.rs`, `Request::unlinked`): each one uses a
     new connection that is never kept or reused, with TLS resumption off. Through the proxy,
     both the outer and the inner TLS session have it off. Sealed sends and presence use them.
  2. **app-core sends sealed** when writing to another account whose profile key it holds:
     messages, receipts and other silent notes, and 1:1 call signals (`Messenger::submit`).
     They go identified to this account's own devices, as message requests (identified by
     design, D-0062) and in groups (MLS, §6.5).
  3. **Falling back.** A 401 (stale access key), a 404 (sealed sender off), any other refusal
     or an unreadable answer sends the message identified, with the same idempotency key. A 429
     keeps it in the outbox and never falls back. A network failure keeps it in the outbox, and
     the retry tries sealed again (a stored send is answered from its idempotency record).
  4. **The certificate key is optional** with `sealed_sender` on. Without it,
     `GET /v1/certificate` answers 404.
  5. **Sealed sender needs the api's franking key.** Sealed sends are stored by the api's send
     path, and every visible message is franked, so without `[api.send] franking_key` (the
     delivery nodes' key) each one was refused as unavailable. `two_cores` found this. The api
     now refuses to start with `sealed_sender` on and no franking key, in every environment.
     Staging and production already required it.
- Evidence:
  - `contacts_write_sealed_and_a_stale_key_falls_back` (A2 gate, against the real api,
    delivery, SurrealDB and Valkey): a request goes identified. A reply and the next message go
    sealed, with the server's `sealed` counter showing it, and arrive attributed to their real
    senders. A stale key gets a 401 and the message arrives identified, once.
  - The other 31 A2 tests now run with sealed sender on and pass.
  - `a_sealed_answer_falls_back_only_when_the_server_takes_none`;
    `unlinked_requests_share_no_connection_and_resume_no_session`.
  - `send_api` (the D-0054 server tests) and the app-core, session and api suites pass.
    Clippy is clean with `-D warnings`.
  - `songbird-ffi`'s `two_cores` runs the real api, delivery and billing binaries with sealed
    sender on and asserts the api's `api_sealed_sends` counter (libwebrtc fetched with
    `scripts/fetch-libwebrtc.sh`). Its first run found item 5.
- Consequences:
  - The server no longer learns who writes to a contact. Each sealed send costs a TCP and TLS
    handshake.
  - **Three residual risks, accepted by the owner on 2026-12-14** ("lets keep them if even
    they didnt solve this", after comparing with Signal and Threema, which leave them open):
    1. The server still sees the IP address and time of every send, so timing next to the
       device's own connection can link the two (THREAT_MODEL §6). Possible later: an
       Oblivious HTTP relay run by someone else; delayed or batched receipts.
    2. The server can force identified sends by refusing sealed ones (a downgrade), as
       Signal's can. Possible later: never fall back once a contact has received sealed sends.
    3. The per-range limit (3,600 an hour, a burst of 200, per /24 or /48) can hold back
       messages from many people behind one carrier NAT. Possible later: blind tokens
       (`crates/tokens`) to limit per account without naming it. Watch the throttle counts
       once it's on.
  - Deploying needs `[api.profiles] sealed_sender = true` (with `secret`). `deploy/dev-vps`
    writes no `[api.profiles]` today.

## D-0329 — Maps load the way MapLibre does, and stay on the device, encrypted

- Date: 2026-12-12
- Status: accepted by the agent (the owner asked for the open map optimizations, and for what
  Signal and WhatsApp do)
- Decided by: agent
- Context: after D-0318 and D-0325, maps had five gaps. An area stayed blank until its tile
  came. Past 512 tiles everything not on its way was dropped at once. Every launch fetched again.
  iOS and Android asked the core for line widths on every frame. Tiles were asked for in row
  order. For comparison:
  - Signal sends a picture of the map, made on the sender's phone with Google Maps (Android) or
    MapKit (iOS), plus a Google Maps link. Google or Apple sees the sender's picking session,
    and there is no live location.
  - WhatsApp shares live location end to end. Its map and places come from providers it
    doesn't name ("Location Data Providers").
  - Threema hosts its own MapLibre tiles and places. Telegram renders previews on its server.
  - MapLibre (Native and GL JS) is the reference for loading tiles: it draws a tile's loaded
    children or ancestors while the tile comes, keeps an LRU cache sized to the view across five
    zooms, keeps a 50 MB SQLite disk cache evicted by last use, and loads the centre first.
- Options considered:
  - **Keeping tiles on disk:** none (every launch asks the server again, which tells it again
    where the person looks); plain files in the cache directory (which tiles are there says
    where the person looked, readable from a device backup or by anyone who opens the files);
    a table in the account's `SQLCipher` store (chosen: encrypted with everything else, gone
    with the account).
  - **What shows while a tile comes:** nothing (the blank square); a lower-zoom tile scaled up,
    or the tile's four children when zooming out (chosen, as MapLibre).
- Decision:
  1. **On the device** (`app-core` store schema 16, `map_tiles`): each fetched tile as the server
     sent it (gzip, or nothing for open sea), with when it was fetched and last used. At most
     48 MiB; past that, the least recently used go first, down to 36 MiB. A tile fetched more
     than 30 days ago is fetched again, so a rebuilt archive reaches the device. The core reads a
     2×2 block from the store first and asks the server only for what's missing. A damaged
     answer is not kept. The server is asked less often, so it learns less (D-0318's blocks).
  2. **In the apps** (iOS, Android, desktop alike): up to 256 decoded tiles (384 on the
     desktop), least recently drawn dropped first. A tile still on its way is drawn from its four
     children when all are here, else from the nearest ancestor up to five zooms up, scaled and
     clipped to the missing square. Stand-ins have no place names, so names never double. The
     centre's tiles are asked for first. Line widths are asked once per zoom, not per frame.
  3. On the desktop an ended live location keeps the person's avatar, faded, as the phones do.
- Not done: cancelling a tile that leaves the view before it comes (MapLibre does). Tiles are
  small and come as blocks, so it waits until it shows up in use.

## D-0328 — Android testers through Firebase App Distribution; FCM wakes Android by default

- Date: 2026-12-12
- Status: accepted by the owner (2026-12-12: the channel, the key's place, and "FCM default +
  UnifiedPush")
- Decided by: owner, on the agent's recommendation
- Context: the iOS app reaches friends through TestFlight against `songbird.chat` (D-0321); the
  native Android app had no way to testers. Its only wake-up was UnifiedPush (D-0176), so every
  person would have had to install a distributor app such as ntfy before being told of a
  message: the owner judged that poor for testers and for everyone after them.
- Options considered:
  - **Channel:** Firebase App Distribution in the existing `songbird-6fab1` (email invite or
    link, no review, no new account) versus Google Play internal or closed testing (needs the
    owner's Play Console account; a new personal one must also run a 12-tester, 14-day closed
    test before production). App Distribution now; Play when the account exists.
  - **Push:** UnifiedPush only (D-0176; a distributor per person); FCM only (nothing for phones
    without Google services); FCM by default with UnifiedPush taking over when a distributor is
    installed, as Signal does the other way round with its own socket. The last.
  - **Firebase configuration:** the `google-services` Gradle plugin versus the four public values
    in `res/values/firebase.xml`, read by Firebase's own init provider. The resources: one less
    build plugin, and the values are in plain view.
- Decision:
  - The release key is a PKCS#12 keystore (RSA 4096, alias `songbird`, valid to 2054) at
    `~/.songbird-secrets/songbird-android-release.jks`, its random password in the macOS
    Keychain; Gradle signs only when `SONGBIRD_ANDROID_KEYSTORE` and its password are in the
    environment (APK signature v2 and v3), so CI and a bare checkout build unsigned. Certificate
    SHA-256 `60:82:F3:47:…:21:6C` (in full in the runbook).
  - `versionCode` 2 is the first tester build; each later one raises it.
  - The app registers FCM's token (`set_fcm_token`, `PUT /v1/push` `fcm`) unless a UnifiedPush
    distributor is saved or is the only one installed; the server keeps one registration per
    device, so whichever was sent last wins, and a distributor's unregistering falls back to
    FCM. FCM's auto-init, Analytics and BigQuery delivery export are off; the token is asked for
    only when FCM is the wake-up. The server sends FCM a high-priority message with no data and
    no notification (`push-providers/src/fcm.rs`, unchanged), so Google learns only that this
    install was woken and when: what Apple learns on iOS.
  - Settings › Notifications and the Privacy Centre now name Google's push service as the
    default and UnifiedPush as the choice.
  - New dependency: `com.google.firebase:firebase-messaging` through `firebase-bom` 35.3.0
    (Apache-2.0 SDK; it brings Google Play services' base and cloud-messaging libraries under the
    Android SDK licence, as Play Billing already does), pinned by SHA-256 in
    `gradle/verification-metadata.xml`; `licences.json` regenerated.
  - Runbook: `docs/RUNBOOKS/android-testers.md` (setup, each build, what a tester does).
- Consequences: D-0176's "no Google services" holds now only for phones with a distributor.
  Lose the keystore and testers must uninstall before the next build installs: the owner keeps a
  copy in the password manager. Play testing later can enrol the same key as its upload key.
  Billing stays out (the Play Console account and Play Billing's sandbox need the owner first).

## D-0327 — An iPhone put away goes offline, so its messages wake it; notices show who wrote

- Date: 2026-12-12
- Status: accepted by the agent (the owner reported the bug from two iPhones, and asked for the
  sender's photo on notices "as WhatsApp does, groups too")
- Decided by: agent
- Context: with Songbird put away but the iPhone unlocked, a message raised nothing. iOS freezes
  the app with its WebSocket still open. Delivery pushes only to a device with no session
  (D-0036), and the server held the frozen one as live until the heartbeat closed it (60 s).
  Meanwhile it wrote messages into a socket no one read, and woke nobody. When the heartbeat
  closed it, nothing pushed either: those messages showed only once the app was next opened.
  The sender saw no Delivered for the same reason. A locked phone was usually past those 60 s,
  so pushes came, saying "Songbird / New message": the notification extension still can't
  decrypt (D-0238, GAP-4).
- Options considered:
  - Push from delivery when a session ends with unacknowledged envelopes. Rejected: the mailbox
    doesn't know which of them were `SILENT` (receipts, syncs, D-0095), so a dropped connection
    would put a false "New message" on the phone, and it would still wait for the heartbeat.
  - A shorter heartbeat. Rejected: it costs every phone radio wake-ups and still leaves a gap.
  - **The app closes its connection as it's put away.** Chosen. The server sees it gone at once,
    and the next message pushes.
- Decision:
  - `Core::go_offline()` (songbird-ffi `go_offline`) closes the delivery connection cleanly,
    sending the last coalesced ACK first, so nothing is redelivered. It keeps the device, and
    `reconnect()` (already called on coming to the front, and on a VoIP wake) opens it again.
    Sends meanwhile fail as network failures and stay in the outbox, as offline.
  - iOS: on going to the background, the app asks for a background task, waits 2 s for what's
    in flight, and goes offline if still away. A call, or a live location being shared, keeps
    the app running and so keeps its connection. Android is unchanged: its process isn't frozen
    on leaving, and FCM covers Doze.
  - **Who wrote, on the notice.** `Notice` gains `from`, `from_name` and `group`, filled only
    when the notice shows its content. Hidden content, the app lock or a locked chat leave them
    empty (THREAT_MODEL's notification row holds). A group's call names no member. iOS makes each
    notice a communication notification: it donates an incoming `INSendMessageIntent` with the
    sender as an `INPerson` and their photo. A group's notice also carries the group's name,
    the group's photo, and this account among the recipients, so iOS draws the group's photo
    with the sender's on its corner. The app adds the `usernotifications.communication`
    entitlement and declares `INSendMessageIntent` in `NSUserActivityTypes`. A notice iOS
    won't take this way shows as before.
- Consequences: a message to a put-away iPhone now raises a push within the 2 s grace. The
  push still says "Songbird / New message", and the sender still sees Delivered only once the
  phone opens Songbird. Both need GAP-4: the notification extension fetching and decrypting the
  message from a store shared with the app, under a lock across the two processes. With that,
  pushed notices get the same photos. `the_app_lock_hides_who_and_what` and
  `a_shown_notice_names_its_sender_for_the_photo_and_a_hidden_one_never_does` cover the rules.

## D-0326 — A linked device gets the phone's history; the desktop's other open items

- Date: 2026-12-11
- Status: accepted by the agent (the owner asked for every item still open after D-0324 fixed)
- Decided by: agent
- Context: D-0324 left seven desktop items open, two of them in the core and the protocol.
- Options considered and decisions:
  - **History for a device just linked** (PROTOCOL §11.10). WhatsApp sends recent history to a
    new companion; ours started empty. Three transports were weighed. The Songbird vault allows
    two creations per account per 180 days, which a single relink would use up. The §11.9
    transfer needs both devices on one network. The **attachment path** fits: key-committing E2E
    encryption, a digest in the pointer, one fetch, deleted on confirmation, 256 MiB cap.
    - The phone writes its chats and messages as a one-time backup (§11) under a fresh recovery
      key, in the single-file form, using the backup writer as it is. It holds no account seed,
      no settings (those come through the synced records the link already shares) and no
      disappearing or view-once messages.
    - It uploads that as an attachment for one fetch and sends its own devices a
      `HistoryTransfer` sync message (content.proto field 13) naming the new device, the pointer
      and the key. Only the named device acts on it, and only once.
    - The new device verifies it whole (the attachment's digest, then every chunk and the
      manifest under the key) and merges it. A message already there stays as it is. Files come
      too while the archive stays under 128 MiB; past that, messages only.
    - Signal asks the user on the phone first. We don't: the person just approved this device
      with the phone (and its PIN or passkey, when set), and it receives every message from now
      on anyway. Quieter wins the tie.
  - **The message lost at the linking moment.** It wasn't lost on the server. Between the new
    device linking (pending) and the phone signing the list, plus the server's one-second
    directory refresh, senders don't address the new device. The phone now writes the history
    5 s after it signs the list, so anything that arrived in that window is in the history.
    Changing the server's send check would have changed every sender for a seconds-long window.
  - **Accepted chats stay accepted.** The backup's `Chat` record gains `accepted` (backup.proto
    field 10), so a chat restored from history or from a backup isn't shown as a message
    request.
  - **A stalled download** spun until the transfer deadline (about 36 h for the 2 GiB ceiling)
    before Retry appeared. An answer that sends nothing for 45 s now fails as a timeout, which
    is what shows Retry. A small request also gets 45 s for its headers. Long polls (25 s) stay
    under it.
  - **The message tone and Focus.** macOS has no public read of Focus without an entitlement
    that needs a provisioning profile (Developer ID apps can't have one). So, in the bundled app,
    message notifications are posted through `UNUserNotificationCenter` with the chosen tone as
    the notification's own sound (copied into the bundle). macOS then silences it under Focus and
    Do Not Disturb as it does for every app. In front, the app plays the tone itself, as before.
    Development builds, which have no bundle identifier, keep the old path.
  - **Pop-out windows.** The photo viewer opened from a chat's own window now covers that window,
    not the main one. A locked chat closes everywhere when Songbird leaves the front (its own
    window goes; the main window goes back to the list), so it asks for the device check again,
    as on the phone.
  - **Memory.** GIFs leaving the photo cache, avatars replaced or forgotten, and the GIF
    picker's stills now release their decoded frames and textures (GPUI keeps them for the app's
    life otherwise). A failed avatar fetch is asked again after 30 s, not on every draw.
- Tests: the history round trip (written, wrong key and a changed byte refused, merged with a
  message already there, accepted state and photo carried, disappearing message left out,
  nothing left on disk); a stalled answer failing long before its deadline; the content vector
  `sync_history_transfer`, checked by the independent encoder; every tone naming a bundled
  file; the stack test `linking.rs` now has a laptop linked later receive Ana's history and a
  message sent the moment it linked.

## D-0325 — Asking for someone's location, and one live map for everyone sharing

- Date: 2026-12-11
- Status: accepted for the beta (owner, 2026-12-11: "implement request location … avatar
  drawn … see both of us on the map how we move live like whatsapp … same for groups"); the
  threat-model rows below are proposed, for the owner's approval
- Decided by: owner (scope); agent (the design)
- Context: D-0318 shipped live location, but no way to ask someone for theirs, a plain pin on
  every map but the live one, and a live map that jumped from point to point. The owner wants
  WhatsApp's behaviour, groups included.
- Evidence (WhatsApp, December 2026): a location request is in Android beta 2.26.48.4
  (WABetaInfo): a third choice in the location sheet beside live and current location; the
  person asked sees a "Location request" bubble with a button to share and may ignore it.
  Nothing is published on expiry, groups, or a declined state. Live location in a group shows
  everyone sharing on one map, each with their photo; each share has its own length and Stop
  ends only this device's. Pins move between updates rather than jumping.
- Options considered:
  - **The request:** a text message ("Where are you?": no answer in one tap, no answered
    state); a new message kind with a typed answer (chosen). As its own `DataMessage` kind it
    couldn't be quoted, starred or deleted like a message, so it is a `Message` part,
    `location_request` (field 15; #85 took 13 and 14 first), alone in its message.
  - **The answer:** a new kind carrying a position (a second path for positions to be checked);
    the existing place or live-location message naming the request (chosen: `LocationPin.answers`,
    field 7, so an old client still shows the place); "won't share" as `LocationDecline` (kind
    tag 24), with no position.
  - **Expiry:** none (a month-old request answered by surprise); enforced by receivers (they
    would drop real answers from slow devices); offered by the answering app for 24 hours from
    `min(sent, stored)` (chosen: the answer is an ordinary message the person chose to send).
  - **The map's motion:** jump to each update; glide over the update interval (lags the truth);
    an eased 1.8 s glide to each new point (chosen), at once with reduced motion or past ~50 km.
- Decision:
  1. **Protocol** (PROTOCOL §5.4): `Message.location_request` asks the chat; it is invalid with
     any other part and never forwarded. Answers are a `Message` whose `LocationPin.answers`
     names the request (a place, or a live location) or a `LocationDecline`. An event's location
     never has `answers`. Test vectors `location_request`, `location_request_answer_live` and
     `location_decline`.
  2. **Core** (`songbird_app_core`, schema 15): `location_replies` keeps each person's latest
     answer by sent time (a decline included, so one delivered late doesn't hide a place sent
     after it), dropped with its request, its answer or its chat. The card shows only answers in
     the request's chat from someone other than its author. `songbird_session` adds
     `request_location`, `answer_location_request` (seconds 0 for a place, else 900, 3,600 or
     28,800 for live) and `decline_location_request`, which refuse the asker's own request,
     another chat's, and one more than a day old; `MessageBody::LocationRequest` carries
     `open_until_ms` and the answers.
  3. **Apps:** "Request location" in the location sheet (1:1 and groups). The card says who
     asked; for the others "Share live location" (15 minutes, 1 hour or 8 hours), "Send current
     location" and "Decline", then their answer; for everyone each answer with its avatar (a
     live one opens the live map on that person) and "This request has expired" after a day. The
     desktop answers with its current location or declines; live location is the phone's, as
     on WhatsApp.
  4. **Avatars on every map:** a sent place, a live bubble and the live map draw the sender's
     profile photo in a ring as the pin, initials when there is none.
  5. **One live map** per chat: everyone sharing now, each pin gliding to its new point; a list
     with "Updated 2 min ago · 43 min left · 1.2 km" (the phones and the desktop say the same
     words; pins glide over 1.8 s with smoothstep, at once with animations off); a tap on a row
     or a pin centres on that person and
     follows them until the map is moved by hand; "Show everyone" and "Centre on me"; at the
     bottom this device's share with "Stop sharing", or "Share live location" to join. One
     share per person per chat, as WhatsApp: a new share (a live answer included) first ends
     the one this device runs there, and the map keeps each person's latest-moved share when
     two of their devices, or an old client, run more than one. The desktop shows the same
     map beside its list: it measures distance from its own fresh fix, else from where this
     account's phone shares in that chat; it starts no share of its own (D-0318).
  6. **Threat-model rows (proposed):** (a) a request, an answer and a decline are end-to-end
     encrypted messages; the server sees only their timing and size, as any message's, so it
     can't tell a request from a short text; (b) a person asked learns nothing they don't choose
     to send: no position leaves the device until they press a button; (c) answers are
     authenticated by their message's sender, so no one can answer, or decline, in another
     person's name; a member can answer a request only in the request's own chat.
- Consequences:
  - A device without D-0325 drops a request as an empty message (the asker sees no answer from
    it) and shows an answer as a plain place or live location. Acceptable in the beta, where
    every app updates together.
  - Nothing new runs on the server; tiles and search are unchanged (D-0318).
  - Answers to a request deleted for everyone, or gone with a disappearing timer, go with it.

## D-0324 — The desktop, audited against WhatsApp Desktop, and what it fixed

- Date: 2026-12-11
- Status: accepted by the agent (the owner asked for the desktop to work better than WhatsApp's)
- Decided by: agent
- Context: an end-to-end audit of `apps/desktop` (report: `docs/reports/DESKTOP-audit.md`),
  live against a dev backend with scripted peers, and in code.
- Options considered and decisions:
  - **Read when looking, not when shown.** WhatsApp marks a chat read as soon as its window has
    focus. Ours marked read whenever a message landed in the open chat, even with the window
    behind another app, the list scrolled up, the app locked or a page over it. Now a message is
    read (and its receipt sent) only when the window is in front, the list is at its end, the app
    is unlocked and nothing covers the chat; it is read the moment all four hold. Stricter than
    WhatsApp on purpose: a read receipt is a claim about a person.
  - **A message request sends no read receipts until accepted** (PROTOCOL §5.10's spirit: a
    stranger learns nothing until the person says yes). On accept, the receipts held for what was
    read go at once if read receipts are on. Tested in `two_cores.rs` and `store::read_of`.
  - **The desktop follows D-0317** (albums from 2 items, layouts by count, bare photos and
    stickers), and an album's menu actions act on every photo in it.
  - **Delete chat leaves a group still joined**, in the core, for all three apps: deleting locally
    while staying a member brought the chat back with the next message and kept others sending to
    this device. Offline, the leave fails and nothing is deleted.
  - **Badge**: unread in chats the list shows at once — not muted, archived, locked, requests or
    channels; a chat marked unread counts one. Shown while the app is locked (a number isn't
    content; WhatsApp and the phones do the same).
  - **Archived chats kept archived don't notify** messages or reactions; calls still ring.
    A chat's delivered notification is taken back once the chat is read, here or elsewhere.
  - **Typing** shows 15 s after the last "started" (PROTOCOL §5.7) and the typist re-says it
    every 10 s.
  - **Shortcuts**: ⌘⇧U toggles read/unread of the chat in front and does nothing with no chat
    (it marked every chat read); ⌘⇧N new group, ⌘E archive, ⌘⇧M mute, ⌘⌫ delete (not inside
    a text field, where it deletes to the line's start). In a chat's own window, chat commands
    act on that chat.
  - **Wake from sleep**: a thread notices the wall clock jumping past its 10 s tick and
    reconnects; the HTTP pool reuses a kept connection only if both the steady and the wall clock
    say it is younger than 30 s (the steady clock stops while a Mac sleeps). Chosen over
    `NSWorkspaceDidWakeNotification` because it needs no platform code and works on Windows and
    Linux too.
  - **Timers off the idle path**: the app-lock watch sleeps until the lock is due (at most 30 s)
    and doesn't run with the lock off; the 500 ms screen-capture poll is gone (every window opens
    through the shell, which protects it); a paused voice note stops its timer. The photo cache
    evicts least-recently-drawn pictures instead of all of them.
- Evidence: screenshots of each fix in the running app (albums of 2, 3 and 5; the call bar;
  read gating with Finder in front; Emoji tab; ⌘⇧U and ⌘E); unit tests in `app-core`
  (`read_of`), `session` (badge, archived notices) and the desktop (timer words; 125 pass).
- Consequences: Android and iOS get the core changes (badge, group delete, request receipts) with
  no app change. Open items and the Android-vs-iOS list are in the report; history for a newly
  linked device needs its own design.

## D-0323 — Pictures from the keyboard: Genmoji in the text, stickers made on the phone

- Date: 2026-12-11
- Status: proposed (waiting for the owner)
- Decided by: agent
- Context: the owner found that Genmoji and the stickers the iOS emoji keyboard makes from photos
  showed on neither phone. The composer's text view didn't take adaptive image glyphs, so iOS
  never offered Genmoji, and its stickers (iOS 18 inserts those as glyphs too) went nowhere. The
  content format had no way to carry a picture inside a text.
- Decision:
  - **Content** (PROTOCOL §5.4): `Message.inline_images` (at most 64) and `inline_files` (at most
    16). Each `InlineImage` covers the bytes of its picture's description in the text body, as a
    `start` and `length`, and names its picture in `inline_files`. The places come in order and
    never overlap. Every file is used, and each is a PNG or WebP of 1 byte to 256 KiB, encrypted
    and uploaded like any attachment. They come only with text, never beside attachments, a
    sticker or view once. New fields rather than a new `Span` kind: today's readers refuse a span
    they don't know, but they ignore new fields and show the description. Notifications, the chat
    list and search read the same words.
  - **A sticker made on the phone** is a `StickerRef` of no pack: an all-zero pack ID and key
    (`OWN_PACK_ID`, hiding nothing) with its artwork attached (PNG or WebP, at most 1 MiB, drawn
    borderless). The new `description` (at most 256 bytes) gives screen readers what it shows.
  - **The core** (`songbird_app_core::inline`): the screens hand over their text with U+FFFC
    where each picture sits, plus the pictures in order. The core puts each description in
    place, bounds it (one line, at most 128 bytes, "image" when it has none), and sends a
    picture used twice only once. Such a text is stored and uploaded like a photo message
    (D-0186/D-0187), so it survives a restart and a retry never makes a second one. File numbers
    are the attachments, else the sticker's artwork, else the inline pictures. An edit's new
    words carry no pictures, and the pictures show only over the text as sent. Forwarding
    uploads the pictures again.
  - **iOS**: the field takes adaptive image glyphs (iOS 18+) and keeps them beside its text.
    One picture alone goes as a sticker, as Messages and WhatsApp send it (at most 512 px).
    Otherwise each picture goes inside the text (a PNG of at most 160 px). Received pictures
    are drawn a line high in the words. A draft or an edit keeps the descriptions.
  - **Android**: content the keyboard commits (Gboard stickers, Emoji Kitchen, GIFs;
    `TransferableContent.Source.Keyboard`) goes at once. A GIF goes as a GIF; anything else goes
    as a sticker (a PNG or WebP kept as it is up to 1 MiB, otherwise redrawn as a PNG). Pasted
    and dropped images still open the look-before-sending sheet. Pictures inside a text are
    drawn as inline content.
  - **Desktop** draws both: pictures inside a text flow with its words, and stickers.
- Evidence: `songbird-content` `pictures_inside_text_are_checked`,
  `a_stickers_description_is_bounded`; `songbird-app-core` `inline::tests` (places,
  descriptions, de-duplication, bounds, a composed message passes validation);
  `crates/songbird-ffi/tests/keyboard_pictures.rs` against the stack: a Genmoji text arrives
  with its pictures, the same bytes on both sides, the chat list reads the words; a sticker
  of no pack arrives with its artwork and description; both forward; wrong input is refused.
- Consequences: iOS 17 has no adaptive image glyphs. A keyboard sticker there is pasted, and
  goes through the photo sheet as a photo. The desktop field can't make these pictures (GPUI
  text input has no glyphs); it only shows them. An animated WebP sticker shows its first frame
  on iOS.

## D-0322 — A message the server refuses for now waits and goes again, instead of failing

- Date: 2026-12-11
- Status: accepted by the agent (the owner asked for the flaky core test found and fixed in the core)
- Decided by: agent
- Context: `chats_settings` timed out on CI about one run in five: Ben never got
  `SaveToPhotos` for Ana's photo, and the log said nothing. With logging on every silent exit,
  it reproduced locally (6 of 40 and 8 of 60 runs, ten at a time against the compose stack).
  Ana's photo went with Ben's access key, which he had published moments before; delivery checks
  the key against its copy of the directory, which follows the registry every `poll_ms` (1 s by
  default, 500 ms in the tests), so it answered `AccessRequired`. `deliver` marked the message
  Failed with no log line: lost for good. The same happens after a contact rotates the key
  (narrowing a profile field to Nobody, or blocking someone) until the directory catches up, or
  for good when the rotated key's notice was missed. Separately, a send refused as
  `Unavailable` or `RateLimited`, or one that met a network failure, stayed in the outbox until
  the next connect, which may not come while the link stays up.
- Options considered: send as a request at once on `AccessRequired` (a contact who refuses
  requests would drop it silently during the lag window); wait inside `deliver` (blocks the
  messenger's actor); keep it in the outbox and try again shortly, then as a request.
- Evidence: `crates/songbird-ffi/tests/access_key_lag.rs` (delivery polling every 10 s: Ben
  rotates his key and tells Ana, who answers at once) fails without the fix (`AccessRequired`,
  the answer never arrives) and passes with it. `chats_settings` ten at a time: 80 of 80 passed
  with the fix; in 20 of them the fresh key was refused once and the retry delivered it.
- Decision:
  - On `AccessRequired` for a send that carried an access key, the message stays in the outbox
    and is tried again after 1 s, then 2 s and 4 s. After three refusals the key is taken as
    stale and the message goes as a request (franked as usual), which reaches a contact who
    accepts requests; the stored key is kept. The refusals are counted in memory per idempotency
    key.
  - The messenger tells its host when a send leaves a message waiting
    (`Messenger::on_outbox_waiting`, with the wait: the server's `retry_after_ms`, or 2 s after a
    network failure). The core then flushes the outbox after that wait, doubling it while
    messages still wait (up to 2 minutes), for as long as the link is connected; offline, the
    next connect flushes it as before (`crates/session/src/outbox.rs`).
  - Every silent exit on the way now logs why: a refusal of any kind, a message waiting in the
    outbox, a changed device list, an envelope that doesn't open, a message this device already
    has, a file the auto-download settings keep for a tap, and a file not saved to photos
    (locked chat, disappearing messages, not a photo or video). No ids or content (invariant 6).
  - The core tests' event wait counts events a lagging receiver missed and prints the count
    when it times out.
- Consequences: a message refused for now is no longer lost; one whose contact's key stays
  refused costs a message request (their per-pair budget), and is dropped silently by a
  contact who refuses requests, as the server already does for strangers. Group sends refused
  as `Unavailable` are still marked failed (`deliver_group`); revisit if that shows up.

## D-0321 — TestFlight buys in Apple's real sandbox, redeemed by the test server

- Date: 2026-12-11
- Status: proposed (waiting for the owner's App Store Connect steps)
- Decided by: agent
- Context: the owner asked how to buy a subscription from a TestFlight build, suggesting mock
  data in development builds. The project's rule is no mocks (D-0184), and none is needed:
  TestFlight purchases already go through Apple's sandbox and cost nothing. They failed for
  three reasons: App Store Connect has no products yet, so StoreKit returns none and the app
  showed only "The App Store isn't selling Songbird's plans here"; the test server's billing
  had no `[billing.apple]` and no products, so a purchase would answer 404 `apple`, which the
  app read as "No subscription found for this device"; and billing's App Store Server API URL
  defaulted to production's, which answers 404 for every sandbox transaction.
- Options considered: a mock catalogue or a StoreKit configuration file in test builds (refused:
  a mock, and billing rightly rejects Xcode-signed transactions); Apple's real sandbox end to
  end (chosen).
- Decision:
  - **Test server** (`deploy/dev-vps`): billing runs in `sandbox` with the four products
    (`plus.monthly`, `plus.yearly`, `family.monthly`, `family.yearly`) and `[billing.apple]`
    for `chat.songbird.app` with Apple Root CA - G3, shipped as `apple-root-ca-g3.cer` and
    checked by `setup.sh` against the SHA-256 billing pins. It needs no credential to redeem:
    it verifies each signed transaction itself. An In-App Purchase key, when given to
    `deploy.sh`, adds Apple's sandbox Server API for renewals and refunds. Store credentials
    live in `/opt/songbird/billing-secrets`, mounted into billing alone (as push's are, D-0097).
  - **Billing**: `[billing.apple.api] base_url` defaults to the environment's host (sandbox's
    for `sandbox`), and setting the other environment's host is refused at start.
  - **iOS**: the Subscription page and paywall say why nothing is for sale: purchases turned
    off in Screen Time; the App Store unreachable (with Try again); or no products, which a
    TestFlight or Xcode build (`AppTransaction`'s environment) explains by naming the four IDs
    App Store Connect lacks. A test build also says its purchases are the sandbox's and free.
  - **Core**: 404 `apple` / `google` read "This Songbird server doesn't take App Store (Google
    Play) payments yet. Your purchase is kept and counts once it does" (the transaction stays
    unfinished and is handed over at the next start); 403 `proof` reads that the server
    couldn't confirm the purchase.
- Evidence: `services/billing` `apple_api_follows_the_environment`,
  `apple_api_of_the_other_environment_is_refused`; `songbird-session`
  `billing_answers_read_in_plain_words`; the generated `billing.toml` passes
  `songbird-billing --check-config`; the Swift files type-check against the iOS 17 simulator
  SDK. Not yet run: a purchase on a phone, which needs the owner's steps below.
- Consequences: the owner's App Store Connect steps (Paid Apps agreement, the subscription
  group and four products at Ready to Submit, the sandbox notification URL, optionally an
  In-App Purchase key) are in `docs/runbooks/billing.md`; then a redeploy, and no new app
  build. Android testers buy the same way through a Play testing track with licence testers
  once the Play side is set up. The production deploy (Ansible) still lacks `[billing.apple]`
  and the products; add them with the production server.

## D-0320 — CI green again for the native-app stack

- Date: 2026-12-10
- Status: accepted by the agent (the owner asked for every PR's CI fixed and merged)
- Decided by: agent
- Context: PRs #76–#81 (the native apps, M2–M6, call handoff, maps) failed CI on format,
  Semgrep, a stale test, a yanked crate and three runner toolchains.
- Decision:
  - `serde`, `serde_core`, `serde_derive` 1.0.229 were yanked: 1.0.230 in all three lockfiles
    (workspace, `crates/songbird-ffi`, `apps/desktop`). Published by dtolnay, already trusted in
    `supply-chain/config.toml`; `imports.lock` refreshed.
  - Semgrep: the desktop's reviewed platform `unsafe` (each module's `allow(unsafe_code)`
    already carries its reason) gets `// nosemgrep: …unsafe-usage` per block, as D-0118 did for
    the camera; `current-exe` in the login-item writer (the path written is this app's own),
    `temp-dir` as the last fallback folder for a save dialog, and `gen-tokens`' `--check` flag
    are marked the same way. No rule changed.
  - `gate_a2` calls `answer_call` with a device name (D-0319) and now asserts the caller's
    answer never carries it.
  - A call's first note to this account's other devices (D-0319) could meet a device list the
    server had newer than the sender's (a device linked moments before: 409 twice), and the
    next note was 120 s off, so the other device never offered to carry the call on
    (`call_switch`'s link test failed every run). A note that didn't go is sent again after
    3 s, then 6 s, 12 s, … up to the usual 120 s.
  - The desktop's tray picks Open and New chat are marked unused on Linux, as Switch and Quit
    already were (Linux shows no tray).
  - A call link's card and name went to a newcomer only as they joined; on a slow machine that
    could arrive before they could take it, and was never sent again, so the newcomer never
    learnt who was there (`call_links` timed out on CI). A participant's first card is now
    answered with this device's own card and, from the admin, the link's name. Only a first
    card is answered, so two devices never echo each other.
  - iOS: Xcode 26.6's Swift 6.3.3 (CI's) crashes building the isolation thunk for a method
    passed as a `Binding` setter (`Proxy.swift`, `ChatInfo.swift`); each is a closure now.
  - Android: CI's Gradle resolves five metadata files the owner's doesn't (bc-jdk18on-bom,
    junit-bom ×2 `.module`, guava-parent 33.4.0-jre and 33.3.1-android); their hashes, checked
    against Maven Central's, are in `verification-metadata.xml`.
  - Both desktop builds (Linux job, and macOS in the iOS job) fetch the pinned libwebrtc the
    calls' media crate links; the cold-cache Gradle run added groovy-bom, kotlinx-coroutines-bom
    1.8.0 and junit-bom 5.13.3 `.pom` hashes too, and aapt2's Linux and Windows jars sit beside its macOS one.
  - `gate_a2`'s `pump` counts `OwnDevicesChanged` (the server's device-list notice, as the app
    hears it since D-0319) as a system message; the desktop's pause test runs at midday so it
    never crosses midnight. The core's storage test resets network usage again until no start-up send of
    Ben's lands after it (it once read 200 bytes).
  - The call tests stop each phone's core and wait for it (`Phone::stop`), as `linking.rs`
    did: a core only dropped stops in the background, and `call_switch` once crashed (SIGSEGV)
    exiting after both its tests passed, libwebrtc's threads still running.
  - `push_live`'s ring-behind-the-backlog wait asks for at least one more APNs request, not
    exactly one: a retry from an earlier step reaching the mock made the count skip past it.
  - The core's one-core-per-process test waits for the states stream to say `Ready` and no
    longer demands `Starting` first: the stream carries the latest state, and a busy runner skipped it.
  - CodeQL: four reviewed line waivers (D-0185) — the group-photo context label (as the
    avatar's), the desktop test peer's two stdout lines about its throwaway account, and a plan
    test's assertion message.
  - A file the auto-download settings allow is tried again on a network failure (four tries,
    waiting 2, 4 then 8 s): one blip had left a received photo undownloaded and unsaved to the
    library until opened, which `chats_settings` caught on a busy runner.
  - An upload that meets a network failure is tried again the same way before it waits for
    the next connect, and says so in the app log: one failed request while still connected had
    left a photo unsent (no error, no log) until a reconnect that never came. The core tests'
    event waits print the app log's last lines when they time out, which is how this showed.
  - `keyed_lookups_take_the_same_time…` compares medians of interleaved lookups instead of
    two sequential means (a shared runner gave 0.64); the 1.5× bound is unchanged.
  - Runners: webrtc-sys 0.3.55 refuses clang below 21 (libwebrtc's hermetic libc++). The core
    job installs clang 21 from apt.llvm.org (key pinned by hash) and sets `CC`/`CXX`; the
    Android job installs the stable NDK r30 (30.0.16248370) and points `ANDROID_NDK_HOME` at
    it. The iOS job installs `bindgen-cli` 0.73.2, which aws-lc-sys needs for the iOS targets.
    The Android job also gets clang 21 for BoltFFI's host build, and the desktop's Linux job
    gets clang 21 with GLib and libva (libwebrtc links them there). The quality-bar, core and
    integration jobs free the image's unused toolchains first (`ld` died of a full disk).
  - `fetch-libwebrtc.sh` unpacks again when the library itself is missing, not only the
    folder: the Android job's restored `target/` cache gave back the folder without
    `libwebrtc.a`, and the core build stopped at copying it.
  - A message's deletes-for-everyone were capped at the first 16 to arrive, so two devices
    that got more than 16 in different orders kept different ones (the convergence property
    test found it). Each deleter now keeps their 16 earliest: the same on every device, and
    one account can only crowd out its own deletes.
- Consequences: the image's NDK and clang no longer decide the build; bump the NDK and clang
  here when libwebrtc's floor moves.

## D-0319 — A live call moves between this account's devices

- Date: 2026-12-10
- Status: proposed (for the owner's approval)
- Decided by: agent (the owner's design, "Switching a call to another device"; refined where the
  code said otherwise)
- Context: a call answered on the phone stayed on the phone. The owner wants to carry it to the
  desktop and back, between any two of this account's devices (iPhone, Android, the desktop on
  macOS, Linux and Windows), with no gap for the other person and nothing new for the server.
- Decision:
  - **Announce.** When a call connects, the device sends this account's other devices a sealed
    `SyncMessage.CallLive` (content.proto field 11): the call, its kind, what joining needs (the
    1:1 peer and call secret, the group, or the call link's grant), the device's own name, when
    it connected and whether it was placed here. It goes again every 120 s and once more,
    `ended`, when the call ends here. It is sealed per device like any sync message, sent with
    `EXPIRES 60` and `SILENT`, goes to own devices only, and is kept in memory, never in the
    store; a note not heard again within 300 s is dropped (a device that died sends no end).
    Validation bounds it (ids, a 64-byte name, one way to join), with vectors and fuzz seeds.
  - **Offer.** The other devices show a quiet bar, "On a call with Mara on Radu's iPhone ·
    Switch here"; on the desktop also in the menu-bar/tray menu ("Switch call here from …") and
    the ⌘K palette. Not while that device has a call of its own.
  - **Switch.** "Switch here" joins with this device's own keys: a fresh `/v1/calls/join` ticket
    (the server already admits any device of the two accounts, or the group's roster, so it is
    unchanged), the media keys from the call secret, the group's exporter or the link's grant, and
    this device's own signed hello. Once the old device verifies the new one's hello as this
    account's device (against the signed device list), the new one sends it `TAKEOVER` on the
    call's encrypted data channel, with its name; the old device leaves by itself, "Moved to
    {name}". A `TAKEOVER` from anyone else is ignored; one that arrives before the hello is kept
    until the hello checks out. The other people's apps keep a newcomer out of sight until its
    hello says whose it is (in a 1:1 call with the other person shown, and in every group and
    link call), and swap an account's device in place when the old one leaves, so they see one
    tile and hear no gap. A newcomer whose hello doesn't come within 3 s is shown as it is,
    unverified: no one is ever in a call unseen. A switched call keeps its first-connect clock.
  - **Move to…** (in the call's More) lists this account's other devices; the note then names the
    one asked (`move_to`). It goes like every other note: to every own device, silent, `EXPIRES
    60`, so the server can't tell an ask from the rest, nor which device was picked. It wakes
    nobody: a push to an iPhone shows there as "New message" (the notification extension can't
    read what a push is for), so a woken ask would put a false alert on every iPhone and iPad of
    the account, and waking only the one picked would tell the server which. The device asked
    rings softly (the ringtone at a third, "Continue the call from {device}", Pick up / Not now)
    for 30 s while Songbird is open or running there, or as soon as it connects within the
    minute; the sheet says so. On Android, with Songbird away, the ask is a notification on a
    channel of its own ("Calls from your other devices"), silent (the soft ring is Songbird's):
    its lock-screen version names the device, never who the call is with, and Pick up opens
    Songbird and moves the call only once the phone and the app lock are open, so whoever holds
    a locked phone can't pull the call onto it.
  - **Names.** Each app tells the core its device's name at start: the macOS Computer Name, the
    Linux pretty hostname (else the hostname), the Windows computer name, the Android device
    name, the iPhone's name ("your iPhone" when iOS answers only "iPhone"). The core tells this
    account's other devices in a sealed `SyncMessage.DeviceNameSync` (field 12, 1 to 64 bytes,
    silent) when it changed since it last told them, and again when the account's device list
    changes (a device linked), retried at 10 s, 60 s and 5 min while a just-linked device isn't
    listed yet. Each device keeps the names it heard (`app.heard_device_names`); its own label
    for a device still wins. So "Move to…" and Linked devices name every device before it has
    been in a call, and "Answered on another device" becomes "Answered on Radu's MacBook".
  - **History: `CallHistorySync`, one history across devices.** A device that held a call to its
    end (it ended there: hung up, missed, declined, failed) sends it to the others as a
    `CallEvent` in `SyncMessage.CallHistorySync` (silent, sealed). The others replace what they
    knew of that call ("Answered on …", or their share of a moved call) with it, unless they
    held the call themselves; a connected call names the device it was on ("Incoming on Radu's
    iPhone · 5 min"), while a missed, declined or failed one is the account's, wherever it rang.
    Removing calls, or clearing the whole history, goes to the others too (`removed`, at most
    256 ids, and `cleared_before_ms`, both new fields), and each device remembers the latest 300
    removed ids and the last clear, so a late copy never brings a call back. Calls from before a
    device was linked never reach it, as messages don't. Each call is validated to name exactly
    one chat; vectors and fuzz seeds cover the new fields. The footnote says the history is
    end-to-end encrypted and synced across the devices.
  - **API.** The core: `live_elsewhere()`, `switch_here()`, `move_call_to(device)`,
    `dismiss_move()`, `set_device_name()`, `CallEnd::Moved`, and `CallInfo`'s `outgoing`,
    `since_ms`, `elsewhere`, `moving_to`, `carried_from`; the same through songbird-ffi.
- Server: nothing new. It already sees own-device sync sends, call joins and room membership.
  The call notes, history syncs and names are opaque sealed bytes of the usual shape, silent,
  to all of the account's devices; nothing wakes a device, nothing names one.
- Fixed on the way: placing a call to someone who had just linked a device failed (a device
  mismatch on the call signal was not retried); now it refetches the list and retries once.
- Consequences: `crates/songbird-ffi/tests/call_switch.rs` moves a live 1:1 call phone → desktop
  → phone against the real stack, with audio both ways and the caller seeing one Ana
  throughout. Driven on the desktop with its dev driver, two linked desktops and a test peer as
  the phone: phone → MacBook ("Switch here") → second desktop ("Move to…", Pick up) → phone,
  the caller's call never ending. The same test checks the names arrive before any call, that
  the desktop's entry for the call becomes the phone's (its whole length, "on Ana's iPhone"), and
  that removing it on the phone removes it on the desktop. A second test moves a call link's
  call from the phone to the desktop and checks Ben never sees Ana twice nor an unidentified
  tile; with the hold-back turned off it fails. Left: an iPhone asleep isn't asked until
  Songbird opens there (the notification extension would have to decrypt pushes itself to wake
  it honestly).
## D-0318 — Maps, place search and live location, all self-hosted

- Date: 2026-12-10
- Status: accepted for the beta (owner, 2026-12-10: Europe tiles built on the test server;
  "Yes, host Photon"; WhatsApp-like sharing with a profile photo on live locations, groups
  included); the threat-model rows below are proposed, for the owner's approval
- Decided by: owner (scope, hosting); agent (the design)
- Context: the native apps had a map that drew nothing: the test server held no tiles (every
  tile answered 204), D-0142's import wrote one RustFS object per tile, and the apps could send
  only a point picked by hand. The owner wants maps from Songbird's own server, the current
  location, nearby places, search, and live location for a chosen time, with no half-done part.
- Options considered:
  - **Tile storage:** one object per tile (D-0142: Europe at z14 is ~60 million tiles, past the
    test server's 19.5 million ext4 inodes); a tile server (Martin, TileServer GL: another
    service to run and expose); one PMTiles archive read by range (chosen: one object, no new
    service).
  - **Search:** none (move the map by hand); Nominatim (a 1 TB PostgreSQL import for Europe);
    Photon on GraphHopper's prebuilt Europe index (chosen: 32 GB download, one Java process);
    a third-party geocoder (it would see every search with the IP address: refused).
  - **Naming a point and nearby places:** reverse geocoding on the server (every pinned point
    would reach it); from the map tiles already on the device (chosen: the server learns nothing
    a map view didn't tell it).
  - **Live location transport:** a server-side location service (the server would hold
    positions); end-to-end encrypted updates on the existing message paths (chosen).
- Decision:
  1. **Tiles** (replaces D-0142 §1): Planetiler 0.11.2 builds the OpenMapTiles schema to one
     PMTiles v3 archive (`--storage=mmap --nodemap-type=sparsearray`, Europe on the 15 GB test
     server); `tools/maps-import` checks its header (v3, MVT, gzip or none, z ≤ 14) and uploads
     it as `maps/v2/tiles.pmtiles` in 256 MiB parts. `api` (`services/api/src/pmtiles.rs`, ~300
     lines, no new dependency) reads the header and directories by S3 range requests, bounded
     (4 MiB per directory and tile, three levels), caches the root and 256 leaves, and reloads
     the root every 10 minutes so a new archive goes live without a restart. Tiles stay gzip on
     the wire when the client accepts it (`Vary: Accept-Encoding`); the server inflates for one
     that doesn't. 204 still means no archive or no tile; 503 a damaged archive.
  2. **Search:** Photon 1.3.0 (pinned by SHA-256 in `deploy/dev-vps/photon/Dockerfile`, runs as
     an unprivileged user, 4 GB heap, on the private network only) with GraphHopper's Europe 1.0
     index. `api` proxies it at `GET /v1/places/search?q=…&lat=…&lon=…&lang=…`: unsigned, its own
     per-IP budget (kind `g`: 1,200 an hour, bursts of 120), the query at most 128 bytes with no
     control characters, the bias point rounded to 0.1° (~10 km) before it leaves `api`, the
     languages en/de/fr/it, ten results reduced to name, detail, kind and point. Nothing is
     logged or cached (`Cache-Control: no-store`).
  3. **On the device** (`songbird_app_core::maps::spots`, `songbird_session::maps`): the z14 tile
     under a point and its neighbours name it (a POI within 15 m, else street and number, else a
     POI within 40 m, else the neighbourhood or town within 3 km) and list up to 40 places within
     1 km, nearest first. Clients ask for gzip and inflate (bounded to 4 MiB). New dependency for
     `api` and `app-core`: `flate2` with its pure-Rust backend (already in the tree for
     `tools/maps-import`, D-0142).
  4. **Live location** (PROTOCOL §5.4): a `LocationPin` gains `live_s` (900, 3,600 or 28,800
     only) and `accuracy_m`; a new kind `LiveLocation` (tag 23) carries the starting message's
     id, the new point, its accuracy, a counter and `stop`. Receivers apply an update only from
     the share's author, in the same chat, while it lasts (until `min(sent, stored) + live_s`),
     with a counter above every one applied; a stop ends it at once. Updates go the way every
     message goes (1:1 outbox, MLS for groups), so a group's members each see everyone sharing.
     Only the device that started a share sends its moves: at least 15 m and 10 s apart, or the
     same point every 60 s so the others see it's live. iOS follows the location in the
     background (`location` background mode, the blue indicator) only while a share runs;
     Android runs a foreground service of type `location` with a Stop action; the desktop app
     shows live locations but doesn't start them.
  5. **The apps:** a location sheet with search, the map around the device's fix, "Share live
     location", "Send your current location", "Send this location" for a moved map, and nearby
     places; a live bubble with the sharer's profile photo as its pin and "until 14:35"; a live
     map for the chat with everyone sharing; a banner over a chat this device shares with.
  6. **Threat-model rows (proposed):** (a) the server sees the search text and a ~10 km area per
     IP address, never which account, and which 2×2 tile blocks an IP address views (§7); (b) live positions are end-to-end encrypted like any
     message, and their rate (one update a minute to one every 10 s while moving) is visible to
     the server as message timing in that chat for the share's length.
  7. **What a map view tells the server** (owner, 2026-12-10: "add both"): from zoom 12 a client
     never asks for one tile alone. It asks for the tile's aligned 2×2 block, the four at once,
     and keeps them (`songbird_session::maps::block_of`; concurrent asks for one block fetch it
     once). So opening a location card tells the server an area about 3 km across at zoom 14 in
     Europe, not the street, at the cost of up to four tiles for the first look at a place
     (later looks, and panning into the block, are served from the device). Tiles, search and
     every other request to Songbird's own hosts go through the device's proxy when one is set
     (SET-21, D-0164), so the server then sees the proxy's address, not the person's. Tor for
     these requests is not built: it's a separate decision (a Tor client in the core).
  8. **Opening a place elsewhere:** "Open in Maps" hands the point to a maps app only when the
     person taps it. iOS lists the installed ones (Apple Maps, Google Maps, Waze, Organic Maps,
     by `LSApplicationQueriesSchemes`), says the chosen app will see the place, and opens Apple
     Maps directly when it's the only one; Android always shows the system chooser for `geo:`;
     the desktop app opens the system's maps app.
- Consequences:
  - **Beta (this server):** Europe tiles (one archive of tens of GB) and the Europe search index
    (32 GB compressed) fit beside the stack; Photon takes up to 6 GB of the 15 GB. Live location costs
    nothing on the server beyond messages.
  - **Production (more servers, the owner's plan):** the planet is ~110 GB of PMTiles built on a
    64 GB machine; tiles are public and identical for everyone, so a cache (Varnish, or a CDN
    that sees only IP addresses and areas, as `api` does) in front of `api` takes the load. For
    10,000 users one `api` serves tiles directly; for 1,000,000 a tile cache plus 2–3 `api`
    nodes. Photon for the planet wants its own server (32–64 GB RAM, ~200 GB disk); `api`
    already reaches it by URL. Live location at 1 % of a million users sharing is ~170 updates
    a second, small next to message traffic.
  - The search index and tiles are updated by rebuilding and re-uploading (runbook); a new
    archive goes live within 10 minutes.
  - A device that doesn't know kind 23 ignores the updates and shows the first point (its
    pin) as a place.

## D-0317 — Photos sent together form one album; a photo alone has no bubble

- Date: 2026-12-09
- Status: accepted
- Decided by: agent (the owner's report: one photo or several "look horrible", on both phones)
- Context: albums were grouped only from four items, so two or three photos came as separate
  full-width tiles; every photo sat in a 4pt frame of the bubble's colour; the picture's box took
  the image's pixel size, so a tall screenshot (1320 by 2868) pushed past the screen; and the
  Attach sheet drew its Cancel three times (a `Group`'s toolbar went to each of its children).
- Decision: photos and videos tagged as one album group from two, laid out by count (two side by
  side, three as one wide over two, four or more as two by two with "+N"), as Telegram and
  iMessage do. A photo, video or album with nothing beside it (no caption, quote, "Forwarded" or
  marks) shows without a bubble, rounded 16pt, with a 0.5pt hairline of the border colour, so a
  dark screenshot of a chat doesn't read as the chat. The picture's box takes the width offered
  and the photo's shape, kept between 3:4 and 2:1 (the viewer shows all of it), and taps stop
  at its crop. Untagged older photos still group by time from four.
- Consequences: verified on both test phones, both directions, one photo, two and three; received
  photos download by themselves, as the auto-download settings already said.

## D-0316 — A call's frames turn by how the phone is held

- Date: 2026-12-09
- Status: accepted
- Decided by: agent (the owner's report: on a video call the iPhone 18 Pro Max's picture showed
  on its side on the other phone)
- Context: the camera tagged each frame with `AVCaptureDevice.RotationCoordinator`'s
  horizon-level capture angle. Measured on both test phones, held upright: the iPhone 16 Pro
  Max's front camera answers 90°, the iPhone 18 Pro Max's (iOS 27.2.1) answers 0°, though its
  frames need the same 90° turn. The receiving side honours the tag, so the 18's picture arrived
  sideways.
- Decision: the turn comes from the device orientation with the mapping WebRTC's own iOS camera
  capturer uses (portrait 90°, upside down 270°, landscape left 180° front / 0° back, landscape
  right 0° front / 180° back); flat on a table keeps the last way it was held. The self view's
  preview layer keeps the coordinator, which shows it upright on both phones.
- Consequences: one mapping on every iPhone, verified on both test phones in both directions.

## D-0315 — Calls set WebRTC's own audio configuration

- Date: 2026-12-09
- Status: accepted
- Decided by: agent (the owner's report: calls connected but were silent both ways)
- Context: CallKit activates the audio session and the app sets `.playAndRecord` with
  `.voiceChat` (or `.videoChat`). LiveKit's WebRTC keeps its own `RTCAudioSessionConfiguration`
  and re-applies it when its audio engine starts on a session that is already active, which is the
  caller's case (the callee answers after CallKit's activation). That configuration still held
  the app's launch default, `SoloAmbient`: measured on the caller, the session dropped to it as
  the call connected, with no input and the loudspeaker route, so the caller neither sent nor
  played sound. The callee's engine starts before activation and kept the right category.
- Decision: wherever the app configures the call's audio it also sets WebRTC's configuration to
  the same category, mode and options. The camera neither configures nor uses the app's audio
  session, so starting it mid-call changes nothing.
- Consequences: verified on two phones: both directions heard, voice and video.

## D-0314 — The store lives outside the app group's container

- Date: 2026-12-09
- Status: accepted
- Decided by: agent (the owner's report: the TestFlight build crashed on every phone, also
  after being closed)
- Context: the store is SQLCipher in WAL mode, kept in the app group's shared container. A WAL
  connection holds a lock on its `-shm` file for as long as it is open, and iOS terminates an app
  that suspends holding a lock on a file in a shared container (RunningBoard, `0xdead10cc`)
  unless it can read a plain SQLite header there, which an encrypted database hasn't. Debug runs
  attached to Xcode never suspend, so only the Release build showed it, on every trip to the
  background. No extension opens the store: the notification extension reads the group's
  defaults, the screen-share extension its socket.
- Decision: the store lives in the app's own Application Support (`Songbird/`, excluded from
  backups). A store an earlier build kept in the group's container moves there once, with its
  WAL, before the core opens it; if the move fails the old place stays in use and the next launch
  tries again, so an account is never stranded.
- Consequences: verified on the iPhone 18 Pro Max: the account and chats moved, and the app no
  longer crashes when it goes to the background. An extension that ever needs the store must go
  through the app, not the file. (Superseded by D-0342: the store is in the group again, and the
  app stops its core before it can be suspended.)

## D-0313 — The test server runs the whole stack

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (the owner's request: deploy "the whole stack including surrealdb, redis,
  iggy, livekit etc." on the Hetzner server, for an associate to test the native apps)
- Context: `deploy/dev-vps` (D-0135) ran only api, delivery and calls, configured as they were on
  2026-11-19: no Iggy mailbox, no profiles, storage, media or requests secrets, no send router.
  The native apps need those (first messages are refused without `[api.profiles]`; every download
  answers 503 without `[api.media]`), and derive `billing.` and `content.` from the server's domain
  (D-0235), which had no service behind them.
- Decision:
  - **Everything that needs no third-party account runs.** Stores: SurrealDB, Iggy, valkey-hot,
    valkey-jobs, RustFS, LiveKit. Services: api (profiles, storage, media, requests, reports,
    send, calls, vault, key transparency, tokens, support), delivery (Iggy mailbox, Valkey router,
    cluster link, the worker's internal link, jobs, requests), calls, worker, push (Web Push
    always; APNs and FCM when `deploy.sh` is given their files), billing (sandbox, no store
    credentials), and the content relay. Left out: GIPHY, the store credentials, passkeys (the
    shipped apps' associated domains don't name a custom server), the deletion journal (it needs an
    Object Lock bucket; optional in development).
  - **Internal mTLS from the stack's own CA**, as `scripts/dev-app-backend.sh` does locally:
    `api.`, `delivery.` and `worker.vps.songbird.internal`. Leaves last at most 90 days, so every
    deploy re-issues them. Delivery has a fixed address (172.30.0.10 on a fixed subnet): its
    cluster link is advertised by IP and its internal link must listen on a private address.
  - **Two more names**, `billing.` (TLS at Traefik) and `content.` (SNI passthrough: the relay
    terminates its own TLS with a certificate `certs.py` exports from Traefik, as for `ws.`).
  - **Push credentials stay in the push container** (D-0097): `/opt/songbird/push-secrets` is
    mounted there alone. The APNs key sent is the sandbox one (development builds); TestFlight
    needs a production key.
  - **Nothing running is touched until every configuration passes `--check-config`.** Then the
    stores start, then api (a new database's schema), then delivery, then the rest. The images
    are distroless, so readiness is read from each service's `/readyz` from the host.
- Consequences: the server matches what the apps were built against. The KT log keys are this
  server's, so release builds with built-in keys won't verify its log (development builds trust
  the first keys they read). Throttles keyed on the client's range see Traefik's address for every
  client (no forwarded-header handling): fine for a few testers.

## D-0312 — The review's lower findings, fixed where they could be

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M6, the owner's "fix everything")
- Context: PHX-M6 listed 14 lower findings.
- Decision:
  - **macOS vault key.** The key is now kept in the data-protection keychain, readable after
    the first unlock, on this device only, as on iOS. A key in the login keychain is moved
    there the first time, and deleted from the login keychain only once the new item reads
    back the same. A build without the entitlement (unsigned, ad hoc) gets
    `errSecMissingEntitlement` and keeps the login keychain, as before. Checked on this Mac:
    the unsigned example reads the same key twice, and the item stays in the login keychain.
    The signed app needs a provisioning profile with its application identifier (owner).
  - **Android Keystore.** A new wrapping key is made in StrongBox where the phone has one,
    falling back to the Keystore's own on `StrongBoxUnavailableException`, or the plain
    `ProviderException` some phones throw. A key already made stays where it is: nothing is
    re-keyed.
  - **Android Web Push.** The P-256 key and the auth secret are sealed under a Keystore key of
    their own (`chat.songbird.push`), each bound to its name. Plain values from older versions
    are sealed on first read and the plain entries deleted.
  - **The desktop's capture protection.** A window the app opens is covered when it opens, not
    at the next half-second check.
  - **The desktop's tray** shows no unread count while the app is locked.
  - **Accessibility under the lock and the cover.** iOS hides the app from VoiceOver under the
    privacy cover too, not only the lock. Android takes the content under the lock, and the
    sheets and dialogs above it, out of the accessibility tree.
  - **A fuzz target for the core's metadata filter** (`metadata_strip`), in the nightly matrix:
    788,389 runs in 60 s found nothing.
  - **Not changed, with reasons:**
    - `songbird-ffi` allows `unsafe` (BoltFFI's generated code, D-0191).
    - `dev-tls` isn't tied to `debug_assertions` (D-0221).
    - Re-entering a backup password for a changed place is D-0309's cost.
    - The desktop's in-process backup form has no FFI boundary to guard.
    - An app with accessibility rights reads what the person reads.
    - The unmaintained transitive crates are D-0311's.
- Consequences:
  - Android's `PhoneAccount.CAPABILITY_SELF_MANAGED` keeps a scoped `@Suppress`, with its
    reason: Android 17 deprecates it for Core Telecom, a rewrite of the call integration to
    be tested on phones. The app targets API 36.
  - The Android and iOS changes are build-checked only, so TalkBack and VoiceOver need a run
    by hand.

## D-0311 — New advisories: patched where a patch exists, two reasoned ignores

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M6 security review); the ignores await the owner's review with the report
- Context: advisories published between 2026-11-29 and 2026-12-06 fail `cargo deny` and
  `cargo audit` on lockfiles this branch did not otherwise change. serde_json 1.0.154: stack
  overflow on deep input, and `RawValue` from a map skipping validation (RUSTSEC-2026-0650,
  -0649). url 2.5.8 in `apps/calls-media`: a stack overflow in `Url::origin()`
  (RUSTSEC-2026-0592). pin-project-lite 0.2.17 and 0.2.18 were yanked. curve25519-dalek 4.1.3
  and 5.0.0: the AVX-512 backend's arithmetic bug (RUSTSEC-2026-0620). chrono: unmaintained
  (RUSTSEC-2026-0543), now a direct dependency of the desktop.
- Options considered: a patch update for each; replacing chrono in the desktop with `time` or
  `jiff`; ignores with reasons and review dates.
- Evidence: serde_json 1.0.157, url 2.5.9 and pin-project-lite 0.2.19 resolve in all six
  workspaces with no other change. curve25519-dalek: as D-0200 found for the ffi workspace,
  no build sets the cfg that turns the AVX-512 backend on, and 4.x has no fixed release (it
  comes through akd_core and ed25519-dalek 2.x). chrono: no vulnerability is filed, and GPUI
  (gpui-pre), LiveKit and pbjson-types depend on it, so dropping the desktop's ten uses
  would not take it out of the build.
- Decision: the three patch updates in every lockfile that had them. RUSTSEC-2026-0620 is
  ignored in the root and desktop `deny.toml` and in `.cargo/audit.toml`, as the ffi workspace
  already ignored it, with review by 2027-03-06. RUSTSEC-2026-0543 is ignored in the desktop's
  `deny.toml`, with review by 2027-03-07, or sooner if a vulnerability is filed.
- Consequences: `cargo deny check` passes in the root, ffi and desktop workspaces. `cargo
  audit --deny warnings` with the root's config passes on the root, ffi, recorder and
  calls-media lockfiles. The desktop's and `apps/device`'s lockfiles still show unmaintained
  notices (instant, paste, rustls-pemfile, ttf-parser, zbus_names, zvariant), all transitive
  through GPUI and the Secret Service crate: `cargo deny`'s `unmaintained = "workspace"`
  tolerates them, and CI runs `cargo audit` only at the root.

## D-0310 — The desktop's key stores never make a key after a refusal

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M6 security review)
- Context: `apps/device` gives the desktop its vault key: the Keychain on macOS, DPAPI on
  Windows, the Secret Service on Linux. Each path either answers Unavailable (no store here,
  on Linux the only way to the 0600 file, D-0283) or Refused. Three faults were found in
  review:
  - On Linux, a failed search, unlock or create answered Unavailable. A locked or denied
    keyring could then have sent the app to a new file key, leaving the real vault
    unopenable.
  - On Windows, a failed write of the wrapped key was ignored, so the next start made
    another key.
  - DPAPI's plaintext output was freed without being wiped.
- Options considered: map every Secret Service error to Unavailable, as before; tell "no
  service" from "the service said no".
- Decision:
  - On Linux, only a failed connection to the Secret Service is Unavailable. Every later
    failure is Refused, and an item is created with `replace = false`.
  - `Keep::save` reports failure, and Windows answers Unavailable when the wrapped key
    couldn't be kept.
  - DPAPI's output is zeroized before `LocalFree`.
  - The desktop's key files (Windows' wrapped key, Linux's file) are written to a new file,
    flushed and renamed.
  - The key read from a file is held in `Zeroizing`.
  - The phones' answer (`KeyAnswer`) prints no key in `Debug`, and is wiped once copied into
    `VaultKey`.
- Consequences: a refused key store shows the core's "secure store refused the key" error
  rather than an empty new vault. Checking each store by hand stays BE-7's, on every system.

## D-0309 — Backup sign-in secrets are write-only at the FFI

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M6 security review)
- Context: `backup_settings()` returned the Nextcloud app password and the S3 secret key to
  Swift and Kotlin, which only need to know where backups go. The brief's rule: no secret
  crosses the FFI unless a screen must show it, and no screen shows these.
- Options considered: a "saved" flag per secret in the record; empty secrets out, and an
  empty secret in keeps the saved one.
- Decision:
  - The secrets cross out empty.
  - When a screen sends settings or a restore source back, an empty password or secret key
    is filled from the saved settings only while the place is the same: the same Nextcloud
    address and user, or the same S3 endpoint, bucket and access key.
  - A changed address never gets the old secret, so it can't be sent to another host.
  - A device with no account has no saved settings, and restores with what was typed.
- Consequences:
  - The phones' scheduled-backup switches keep working without the secret.
  - Changing a saved Nextcloud or S3 place in the phones' editors asks for the password
    again (their Save needs it), which is right for a new host.
  - The desktop holds the core in its own process, so this boundary isn't there. Its form
    edits the core's config directly, with the fields masked.

## D-0308 — "Share a window" only where the system lets the person pick one

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M6 security review)
- Context: the desktop's call sheet offered "Share a window" on every system. On macOS,
  ScreenCaptureKit's picker chooses the window. On Windows and Linux, `calls-media` had no
  window picker and shared whichever window the system listed first, perhaps another app's.
- Options considered: build a window picker for Windows (Graphics Capture) and Linux (the
  portal's window type) now; offer the screen only there.
- Decision: "Share a window" is offered on macOS only. `desktop_screen` refuses a window share
  on other systems instead of taking the first window listed.
- Consequences: CL-13 on Windows and Linux shares the whole screen, which the sheet says
  includes notifications. A real window
  picker on each reopens this.

## D-0307 — With the app lock on, notifications say nothing, and a notice opens a locked chat to its lock

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M6 security review)
- Context: a person who sets an app lock has put Songbird's content behind it. Notices
  showed the sender and the text unless "Hide notification content" was also on.
- Further faults found in review:
  - A notice for a locked chat opened the chat itself on iOS and Android, around the chat's
    check.
  - Android's notice intent was exported by the activity, so another app could name a chat
    to open.
  - The iOS notification extension started from the push's own content, so any field the
    server set would show.
- Options considered: leave the lock and the notices independent, as NSH did; hide content
  under the lock.
- Decision:
  - With the app lock on, a notice is "Songbird" with "New message" or "Incoming call", as
    "Hide notification content" gives.
  - A notice opening a locked chat goes to that chat's lock.
  - Android's notice intents carry a per-install random token, checked in constant time.
  - The iOS extension builds a fresh notice.
- Consequences: people with an app lock see less in their notices, by design. Turning the lock
  off brings content back unless "Hide notification content" is on.

## D-0306 — NSH is removed; the design sources live in `design/`

- Date: 2026-12-07
- Status: proposed (M6 ends with the owner's approval)
- Decided by: agent (M6), awaiting the owner
- Context: D-0190's plan ends with removing the NSH app (`apps/ui`) once nothing in it is
  the only implementation of something the native apps or the core need. The colours,
  glyphs, icons and sounds of the native apps were generated from files inside `apps/ui`.
- Options considered: keep `apps/ui` frozen in the tree; move only what is read, byte for
  byte, and remove the rest.
- Evidence: PHX-M3, M4 and M5 list each feature's state per platform. Where NSH had
  something the native apps don't (the tablet's third column, SH-4), it is UI that each
  platform builds its own way, not a capability. The core, the ffi and the native apps
  build and test without `apps/ui` (PHX-M6's gate).
- Decision:
  - `design/` holds `theme.json`, the token and glyph sources, the app icons and the sounds,
    byte for byte from `apps/ui` at `a8fd6c6`. `tools/gen-tokens`, the glyph scripts, the
    icon renderer, the contrast check and the macOS bundle read them there.
  - Removed: `apps/ui`, the Android Gradle host of NSH (`apps/android`), `apps/camera` (built
    on NSH's platform crates; no native app uses it, and its fuzz targets with it), NSH's iOS
    packaging and its copy of ScreenShare, and the phones' modules of `songbird-device`
    (Android, iOS, CallKit, push, StoreKit, screen sharing, call audio), now Swift's and
    Kotlin's.
  - NSH stays in git history at `a8fd6c6` as the reference.
- Consequences:
  - One look, from one source, for three apps.
  - The removal is a commit of its own, so it can be reverted alone.
  - Windows and Linux parity is not re-checked after the last merges (PHX-M6 says what that
    means), so this waits for the owner's approval with that known.

## D-0305 — The desktop sends files of up to 100 MB, as the phones do

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0284)
- Context: NSH's attach and drop say files of up to 256 MB can be sent.
- Options considered: NSH's 256 MB; the core's own limit.
- Evidence: the core refuses a file over `MAX_FILE` (`crates/session/src/media.rs`, 100 MB),
  the server's object limit, and the iOS and Android apps say the same.
- Decision: the desktop checks a picked, pasted or dropped file against `MAX_FILE` before it is
  staged, and a larger one is refused in words: "It is larger than 100 MB, the most Songbird
  sends."
- Consequences: one limit on every device. A larger server limit changes `MAX_FILE`, and the
  desktop follows it with no change of its own.

## D-0304 — The desktop composer has no camera

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0284)
- Context: NSH's attach menu has Camera, and records video (MSG-50, GAP-11, BE-26). A computer's
  camera is used for calls (D-0299).
- Options considered: a capture sheet on the call camera's path (macOS only); files only.
- Evidence: the call camera (AVFoundation) exists on macOS alone; Windows and Linux have no
  capture path here. A desktop's photos and videos are files already, reached by the file
  dialog, paste and drop. The core reads a video's duration and size; there is no poster
  frame without a decoder.
- Decision: no Camera in the desktop's attach menu and no video recording. Photos and videos
  come from files, paste and drop; a video's bubble shows its duration and size, without a
  poster, and plays in the system's player.
- Consequences: MSG-50, GAP-11 and BE-26 are decided on the desktop. A capture path on all
  three systems reopens them.

## D-0303 — A label on Linux is named by its value too

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0192)
- Context: words the desktop draws as text (a time label, a notice, a count) are GPUI elements
  with the Label role. VoiceOver and UI Automation read their accessible name; on Linux, Orca
  read nothing for them.
- Options considered: give each label a text interface in GPUI's AccessKit adapter; set both
  the name and the value on every label in the app.
- Evidence: AccessKit's AT-SPI adapter names a Label node from its value, not its label. The
  Linux VM's tree (`docs/reports/PHX-M5/linux-atspi-run.log`) showed unnamed labels before and
  named ones after.
- Decision: one `Spoken` trait (`design/parts.rs`): `.spoken(words)` sets the Label role, the
  name and the value together, and every area uses it instead of `.role(Role::Label)` alone.
- Consequences: a label reads the same on the three systems. A label written without
  `.spoken()` is silent on Linux, so new code uses it.

## D-0302 — The desktop links GIO for libwebrtc on Linux

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0151)
- Context: on Linux the app failed to link: libwebrtc's screen capture asks the desktop portal
  over D-Bus through GIO, and webrtc-sys only reads GLib's headers.
- Options considered: patch webrtc-sys; link the three GLib libraries from the app's own
  `.cargo/config.toml`.
- Evidence: the undefined symbols were all `g_*` from `screencast_portal`; adding
  `-lgio-2.0 -lgobject-2.0 -lglib-2.0` after the static library resolves them, and the app runs
  in GNOME.
- Decision: `apps/desktop/.cargo/config.toml` links GIO, GObject and GLib for Linux targets.
  Building also needs ALSA's headers (`libasound2-dev`) for cpal.
- Consequences: GLib is a runtime dependency on Linux, as it already is for every GNOME and
  KDE desktop. A webrtc-sys that links it itself lets this go.

## D-0301 — The desktop's conversation: no Unblock, the unread divider, and system alerts

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0208)
- Context: NSH's conversation offers Unblock on a blocked chat, puts the unread divider over the
  first unread message, and asks before destructive actions with its own sheet.
- Options considered: copy each as NSH has it; follow what the server allows a linked device
  and what the platform does.
- Evidence: `DELETE /v1/blocks` answers 403 to a linked device, and a desktop is always linked
  (D-0208). Blocks are kept per device and nothing syncs them, so the phone's unblock never
  reaches the desktop. The conversation loads a window of messages; more unread than it holds
  leaves the first unread one unloaded. GPUI's prompt is the system's alert, which screen
  readers and the development driver both reach.
- Decision: a blocked chat says it can be unblocked on the phone, with no Unblock button that
  would be refused. When more is unread than is loaded, the divider sits at the top of what is
  loaded. Asking first (delete, block, clear) uses the system alert.
- Consequences: unblocking from the desktop waits on blocks synced across devices in the core,
  which also lets the phone's unblock reach the desktop. Recorded as a core gap in
  `docs/reports/PHX-M5.md`.

## D-0300 — What the desktop's chat list leaves out, and how it reaches channels

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0284)
- Context: NSH's chat list has a one-time announcement card (SH-10), a Scan QR action in New
  chat, an Undo on the archive toast and a channel directory (MSG-91, GAP-23).
- Options considered: copy each as NSH has it; keep only what the core really backs.
- Evidence: NSH's announcement card is fixed text with a comment that it should come from the
  server's signed notices; the core has no notice source and stores no dismissal, and the card
  tells the reader to link their computer, which is wrong on the computer. The core has no
  channel directory. The desktop has no camera path for scanning. The shared toast takes no
  action.
- Decision: no announcement card until the server signs notices; New chat offers "Copy your
  link" instead of Scan QR; Find channels follows a channel by its link (a wrong link is said
  plainly and Follow stays off); archiving says so in a toast without Undo, and the chat comes
  back from Archived.
- Consequences: SH-10 is decided, not built; MSG-91 and GAP-23 are decided. A notice source in
  the core, or an action on toasts, reopens them.

## D-0299 — Calls on the desktop: tones, history words, the camera and the lobby

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0151 and D-0281)
- Context: the calls area needs a ringtone, wording for calls that never connected, a camera on
  three systems and a lobby notice that fits the call screen.
- Options considered: system sounds or NSH's own files; NSH's or iOS's history words; a camera
  crate for all three systems now, or AVFoundation on macOS first.
- Evidence: `cpal` 0.16 is already in the tree under `songbird-recorder` (MIT/Apache-2.0) and
  plays on CoreAudio, WASAPI and ALSA; NSH's ringtones are in `apps/ui/assets/sounds` (copied
  byte for byte). iOS says Declined and No answer for zero-length calls. AVFoundation is reached
  through objc2 (D-0288) with no new crate.
- Decision: ringtones and tone previews play NSH's wav files through `cpal` on the default
  output; history says Declined / No answer / Group as iOS does; the camera is AVFoundation on
  macOS only for now (`calls::system::CAMERA`), and Windows and Linux offer no camera switch
  rather than a dead one; the lobby notice names the person ("Mara Ionescu wants to join") with
  short Admit and Deny buttons whose accessible names keep the person's name; narrow, the
  return-to-call bar sits in the title band.
- Consequences: video calls on Windows and Linux receive video but don't send it until a camera
  path is built there (open in PHX-M5.md, CL-ids noted). Own-camera frames and screen sharing
  need the owner to answer the macOS privacy prompts.

## D-0298 — A linked desktop's backups, recovery key and passkey link

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0208)
- Context: the desktop links and never registers (D-0208), yet Chat backup (BK-1..8) needs a
  recovery key, and Link this device can use a passkey (ON-14).
- Options considered: share the phone's recovery key; give the desktop its own; check a typed
  key as it is typed or after.
- Evidence: the core makes a device's own recovery key on first ask; `RecoveryKey::parse` is not
  exported from the core and exporting it would add `songbird-backup-format` to the desktop; an
  unsigned macOS build gets NotAllowed from the system passkey sheet.
- Decision: the desktop's recovery key is its own, shown only after `lock::confirm` and followed
  by a check of its last group; restore checks the key through the core's answer and shows the
  typo the core found; a second copy goes only to Songbird's servers or an encrypted file (no
  second sign-in); Link this device offers "Use a passkey instead" beside the PIN and says
  plainly when no passkey answered.
- Consequences: the passkey path needs the owner's Associated Domains / webcredentials
  entitlement on the signed app; until then the PIN is the way in. Restore shows one
  indeterminate stage because the core reports none.

## D-0297 — What a linked desktop shows but can't change

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0208)
- Context: some account actions are the main phone's only; the server refuses them from a linked
  device (403, or "Only your main phone can do that").
- Options considered: show them as switches that fail; hide them; show them as facts.
- Evidence: driven against the development backend from a linked desktop: the away period,
  unblocking a contact, the invite link, PIN and passkeys, and linking another device were all
  refused by the server.
- Decision: they are shown read-only, with one sentence saying the phone does it ("Blocked. Only
  your phone can unblock Mara."); nothing on a linked desktop is a switch that can't act.
- Consequences: a desktop that is ever the main device (not planned, D-0208) shows them as
  controls; the code paths are built for that case.

## D-0296 — The You list's shape and how settings are changed on the desktop

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0284)
- Context: NSH's You list has rows for Lists, Presence and nudges, and Proxy, and none for
  Backups or About; settings are written whole, so two quick changes can undo each other.
- Options considered: NSH's rows exactly; rows for what has its own page on desktop.
- Evidence: Lists live in Chats settings, Presence beside Privacy, the proxy in Server
  connection; the core cannot change the endpoint or proxy of an existing account and has no
  getter for the one kept in the vault; NSH's auto-download has a mobile-data column that
  nothing reports on a computer.
- Decision: no rows for Lists, Presence and nudges, or Proxy (search still leads to their pages);
  rows for Backups and About; Replay welcome opens as a sheet; each change is applied to the
  newest settings one at a time (`you::parts::change_settings`); Server connection shows the
  configured endpoint read-only and Proxy shows its host only; auto-download on the desktop
  follows the Wi-Fi column and says the other is the phones'; the WhatsApp page says the bridge
  isn't open and has no controls (D-0184).
- Consequences: SET-21 (changing the proxy) is open on the core; SET-22, MSG-99 and GAP-1 are
  decided.

## D-0295 — The desktop's menu bar icon, tray and closing the window

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0284)
- Context: DT-5 asks for a menu bar or tray icon with the unread count, and DT-1 for what closing
  the main window does.
- Options considered: one cross-platform tray crate for all three; the platform's own on macOS,
  a small crate on Windows, and Linux by its desktop.
- Evidence: GPUI has no tray. On macOS an NSStatusItem is reached through objc2 (D-0288). On
  Windows `tray-icon` 0.28.0 (MIT OR Apache-2.0, with muda 0.22.2, keyboard-types and dpi) works
  with GPUI's message loop and builds without its GTK backend (`default-features = false`).
  Stock GNOME shows no tray icons without an extension, and other Linux desktops need GTK or
  libappindicator. GPUI's activate on Windows restores a minimised window but doesn't show a
  hidden one.
- Decision: macOS: an NSStatusItem with the unread count, Open / New chat / Quit. Windows:
  `tray-icon` (Windows target only) with the count in its tooltip and the same menu. Linux: no
  tray and no switch for one (the reason is in `desktop::tray::OFFERED`). With the icon showing,
  closing the main window keeps Songbird running and connected (hidden on macOS, closed and
  reopened at its place on Windows); without it, closing quits. Open at login uses SMAppService
  on macOS, the Run key on Windows and XDG autostart on Linux.
- Consequences: the Windows tray is built, not yet run (the Windows VM's disk is full); its
  icon gets a GUID after Authenticode signing. `cargo tree -i openssl-sys` stays empty for every
  target.

## D-0294 — Notifications on the desktop: the system's, from the bundle, without Reply

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0284)
- Context: DT-10, NT-1, MSG-95 and GAP-5 ask for notifications per chat with a tone, Mark as
  read and Reply.
- Options considered: UserNotifications through objc2; GPUI's `show_system_notification`.
- Evidence: GPUI's system notifications take buttons only, no text field. macOS delivers them
  only to a bundled app (D-0289) after the user allows it.
- Decision: GPUI's system notifications, one per chat by tag, with the core's title and a Mark
  as read action; no Reply action (GAP-5 decided); Desktop settings say notifications need the
  installed app; the tone is NSH's file through NSSound on macOS and the system's sound on
  Windows and Linux.
- Consequences: delivery to Notification Center is built and waits on the signed bundle for a
  check by hand.

## D-0293 — Buying and sharing on the desktop

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0129 and D-0184)
- Context: PL-6 asks what a desktop offers for buying a plan; PL-7 shares invites; GPUI has no
  share sheet.
- Options considered: no buying on desktop; the EU provider's checkout in the browser; an app
  store.
- Evidence: the core's `checkout` returns the EU provider's page; `subscription()` and `renew()`
  report the result; the development backend has no payment provider and says so.
- Decision: the desktop buys only through the EU provider's checkout in the browser, then checks
  `subscription()` every 5 s for 15 minutes (Stop waiting ends it) and renews; Restore runs
  subscription, renew, claim seat and refresh plan; sharing copies the text to the clipboard and
  says "Copied. Paste it into any app to share it."; a failure shows the server's reason;
  "Was this helpful?" Yes says "Glad it helped." and sends nothing.
- Consequences: a real paid checkout is the owner's check by hand.

## D-0292 — Sounds, voice notes and emoji on the desktop

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5); crates approved by the lead per the plan's dependency rule
- Context: voice notes must play on three systems; tones and ringtones need an output; the emoji
  picker needs the full, searchable set (GAP-26).
- Options considered: platform players per system; `rodio`; `symphonia` decoding through `cpal`.
- Evidence: `cpal` 0.16 is already in the tree under the recorder. `symphonia` with
  default-features off and only aac, isomp4, wav and pcm decodes what the core sends; it is
  MPL-2.0, like `hpke-rs` already allowed per crate in `deny.toml`. The `emojis` crate is
  MIT/Apache-2.0 and carries Unicode's names and groups.
- Decision: `cpal` plays every sound; `symphonia` (those features only, its own commit, a
  per-crate MPL-2.0 exception) decodes voice notes behind `rich/sound.rs`; `emojis` backs the
  picker.
- Consequences: no system player differences between macOS, Windows and Linux.

## D-0291 — Small desktop rules the areas share

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (M5, under D-0284)
- Context: ten areas were built at once; a few rules came up in several.
- Decision: an alert names its action in one word (Clear, Delete, Exit, Reset, Turn off, Remove),
  so the action never shares a name with the row behind it; a value that can't be changed is
  read as text, not offered as a button; the info pane's avatar is 96 pt so the third column
  fits; a failed report or ticket says plainly that it couldn't be sent and why.
- Consequences: screen readers hear the same words the buttons show.

## D-0290 — libwebrtc for arm64 Linux and arm64 Windows is pinned beside the others

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (under D-0151)
- Context: the desktop app links LiveKit's prebuilt libwebrtc for calls (D-0151). Only the x64
  Linux and Windows archives were pinned, but the Linux and Windows VMs on the development Mac
  are arm64 (Apple's virtualization runs no x64 Linux), and arm64 Windows PCs exist.
- Options considered: build the desktop without calls in the VMs; pin the arm64 archives of the
  same release.
- Evidence: GitHub's recorded SHA-256 for release `webrtc-a545de4`
  (`gh api repos/livekit/rust-sdks/releases/tags/webrtc-a545de4`, 2026-12-07) matches the two x64
  pins exactly; the same listing gives `webrtc-linux-arm64-release.zip` (172 MB) and
  `webrtc-win-arm64-release.zip` (113 MB).
- Decision: both pinned in `supply-chain/libwebrtc.sha256`; `scripts/fetch-libwebrtc.sh` knows
  their Rust targets (`aarch64_unknown_linux_gnu`, `aarch64_pc_windows_msvc`). The script still
  refuses anything whose hash differs.
- Consequences: the desktop builds with calls on arm64 Linux and Windows. Same release, same
  licence and audit status as D-0151's archives.

## D-0289 — The macOS bundle is made by a script from NSH's manifest, unsigned

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: macOS lets only an app bundle send notifications, add itself as a login item or show
  its own Dock icon (DT-8, DT-10). A development build is a bare binary. Signing and
  notarisation are the owner's.
- Options considered: `cargo-bundle` or a packager crate; a short script.
- Decision: `apps/desktop/scripts/bundle-mac.sh` makes `Songbird.app` from a built binary: NSH's
  macOS icon at every size (`sips`, `iconutil`), an `Info.plist` with NSH's id
  (`chat.songbird.app`), name, version and the usage texts read from `apps/ui/nsh.json`, so the
  two can't drift, and `Songbird.entitlements` beside the bundle for the owner's signing. It
  signs nothing.
- Consequences: no new tool in the build. Windows and Linux packages are still to be chosen when
  the desktop ships.

## D-0288 — The desktop's link flags and macOS crates

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: libwebrtc (D-0151) keeps Objective-C categories in a static library, which Apple's
  linker drops unless told to load every Objective-C member; the device crate's Swift (passkeys,
  D-0172) names the Swift runtime by `@rpath`. The app also needs AppKit where GPUI has no call
  (the development driver's accessibility reads, the Dock, menus GPUI doesn't cover).
- Decision: `apps/desktop/.cargo/config.toml` passes `-ObjC` and `-rpath /usr/lib/swift` on
  Apple targets, as `apps/ui` does. `objc2`, `objc2-app-kit` and `objc2-foundation` (MIT, already
  in the tree under GPUI, maintained, no `unsafe` beyond the calls themselves) are macOS
  dependencies of the app.
- Consequences: without the flags the app aborts at start (a missing Swift library, missing
  libwebrtc categories). Any further Apple framework comes as one more `objc2-*` crate, recorded
  here.

## D-0287 — Development builds of the desktop carry no debug information for dependencies

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: the tree under the app (GPUI, LiveKit, libwebrtc's bindings, the core) is large. With
  full debug information the target directory was three times the size and linking took most
  of a rebuild, on a Mac where several milestones build side by side.
- Decision: `[profile.dev.package."*"] debug = false` in `apps/desktop/Cargo.toml`; the app's own
  crate keeps its line numbers. `chrono` (local times for rows, day separators and "last seen")
  and `qrcode` (the link code, a username's and a safety number's QR), both MIT or Apache-2.0
  and already used by the NSH app (D-0110's sibling choice), are the app's only other direct
  additions besides D-0286's.
- Consequences: a backtrace into a dependency has no line numbers in a development build. Release
  builds are unaffected.

## D-0286 — The desktop decodes and scales pictures with the `image` crate

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: a profile or group photo is made small before it is set (at most 640 px square, as the
  phones do), and a photo's size and blurhash go with it when it is sent.
- Options considered: the system's image frameworks through objc2 (macOS only); `image`.
- Decision: `image` 0.25 (MIT or Apache-2.0, maintained, already in the tree under GPUI) with
  only the JPEG, PNG, GIF and WebP codecs, in `core/picture.rs`.
- Consequences: one code path on the three systems. These codecs don't read HEIC; what the app
  does with a HEIC file is decided with the rich messages (later in M5).

## D-0285 — A development driver runs the desktop app from a script

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: M5 had to run every screen on the real core against the development backend, with
  test peers, and prove it with screenshots and the accessibility tree. The Mac's screen was
  locked: the window got no frames from the system, `screencapture` and screen recording failed,
  and nobody could click.
- Options considered: computer use or AppleScript (impossible while locked); GPUI's test
  platform (not the real window or the real accessibility tree); a driver inside the app.
- Decision: `src/dev.rs`, compiled only with `dev-tls` (development builds against the
  development backend; a release build has none of it). It follows `<SONGBIRD_DEV_DRIVER>/commands`
  and writes results: presses controls through the NSAccessibility tree VoiceOver reads (so
  what a screen reader can't reach can't be pressed either), clicks with the mouse at an
  element, types, sends keys, resizes, opens pages by name, writes the accessibility tree, and
  draws a frame itself before and after each command. The `dev-shots` feature turns on
  `gpui-kit/test-support` so `shot` renders the window's last frame into a PNG, which needs no
  screen-recording permission and shows nothing but the app. Scripts in `apps/desktop/scripts`
  start the app, headless test peers (a real core each) and the link step.
- Consequences: every screenshot in `docs/reports/PHX-M5/` comes from the app's own frame. The
  driver is macOS-only; Windows and Linux are checked with `uia_check` and `atspi_check.py`.
  A person still has to listen to VoiceOver once.

## D-0284 — How the best of both designs (D-0248) lands on the desktop

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (under D-0248)
- Context: D-0248 keeps NSH's design where it is Songbird's own and the platform's where NSH only
  imitated a control. On a desktop GPUI draws everything, so the platform's part is behaviour
  more than controls.
- Decision: the platform wins for menus (the menu bar, context menus on right click and the
  keyboard), window chrome (macOS's hidden title bar with the traffic lights, the system's own
  title bar on Windows and Linux), keyboard shortcuts with the platform's modifier, scrolling,
  focus (Tab order, focus rings, Return, Space, Escape), text selection and editing, alerts and
  file dialogs, hover and tooltips. NSH wins for receipt circles, quiet chat rows, the lists
  capsule, bubble details, the floating composer, the call screen, the floating panes and the
  destination bar, its copy, colours and icons. One code path draws three skins (Apple, Fluent,
  Adwaita) from the generated tokens; quieter wins ties.
- Consequences: the desktop app behaves like a Mac, Windows or GNOME app around Songbird's own
  content, and looks the same on the three apart from the skin.

## D-0283 — On Linux with no Secret Service, the vault key is the user's own file, and the app says so

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: the vault key lives in the system's secure store (BE-7, D-0172): the Keychain, DPAPI,
  the Secret Service. A Linux desktop with a bare window manager, or a container, has no Secret
  Service.
- Options considered: refuse to start; keep the key in a file readable by this user only.
- Decision: the key is generated with AWS-LC's randomness into a 0600 file in the app's data
  directory, and the app says on the Privacy page and in Server connection that the keys aren't
  under a keyring. macOS and Windows never fall back: if their store fails, the core doesn't
  start without it.
- Consequences: on such a Linux machine, anyone who can read the user's files can read the
  vault. That is said plainly, not hidden.

## D-0282 — Development builds may keep the vault key in a file

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: an unsigned development binary, rebuilt every few minutes, is a new program to the
  Keychain each time, which then asks for the login password, and nobody can answer under the
  driver (D-0285).
- Decision: with `dev-tls` only, `SONGBIRD_DEV_FILE_VAULT_KEY` keeps the key in a 0600 file in
  the data directory; the development scripts set it. Release builds have no such switch.
- Consequences: development data directories hold their key beside them; they are test accounts
  on the development backend only.

## D-0281 — The desktop keeps its own copy of the call media adapter, for now

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: the core's `CallMedia` is implemented over LiveKit by the phones' adapter in the FFI
  crate (`crates/songbird-ffi/src/media.rs`). The desktop calls the core directly and links no
  bindings (D-0190), so it can't take the adapter from there.
- Options considered: move the adapter into a shared crate now; copy it into the desktop.
- Decision: `apps/desktop/src/core/media.rs` is the same adapter, kept in step by hand, with the
  desktop's own audio input choice (the microphone, or PCM for the headless test peer) and
  screen sharing through libwebrtc's capturer.
- Consequences: a change to one adapter must be made to the other until they move to one crate,
  which is the follow-up once M5 lands.

## D-0280 — The desktop app's shape: one core on the main thread, areas behind small contracts

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: M5 builds the GPUI desktop app (D-0190) on the real core, at parity with NSH, in many
  parts at once.
- Decision: `apps/desktop` starts the core once and mirrors its observables into one GPUI entity
  on the main thread (`core::model`); async core calls run on the core's runtime and answer on
  the main thread. Each area of the app (onboarding, chats, chat, rich messages, info, spaces,
  calls, You, settings, plans, backups, help, lock, desktop) lives in its own module behind the
  few functions its `mod.rs` names, and areas call each other only through them. The design
  system (`design/`) draws NSH's generated tokens and icons; the shell (`shell/`) owns
  navigation, the floating panes, layers and the info pane.
- Consequences: areas could be built side by side and merged without touching each other's
  files. The shell and design system are the only shared code.

## D-0271 — On Android, each tone's sound and vibration live in its notification channel

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: the iOS app keeps the sound, vibration and importance of each tone (messages, groups,
  calls) in Songbird's settings. Since Android 8, a notification's sound, vibration and importance
  belong to its channel, and once a channel exists only the user can change them, in the system's
  settings.
- Options considered: Songbird's own settings, deleting and remaking channels whenever one
  changes; the system's channel settings, linked from Songbird.
- Decision: one channel per tone. Songbird's Notifications page keeps what is Songbird's (which
  tone, previews, what shows on the lock screen) and links each tone to its channel's system
  page for sound, vibration and importance. The ring channel itself is silent: the app plays the
  ringtone, so a new choice applies at once and follows silent and vibrate (D-0251).
- Consequences: no remade channels, which Android limits and which lose what the user set.
  Settings synced from another device don't carry a tone's sound to Android.

## D-0270 — Android's app icons are activity aliases

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: NSH has four app icons (SET-12), with every icon but the first for Plus. iOS changes
  its icon through `setAlternateIconName`. Android has no such call.
- Options considered: activity aliases, one per icon, with one enabled at a time; a shortcut on
  the home screen.
- Decision: one `activity-alias` per icon in the manifest. Changing the icon enables the chosen
  alias first, then disables the others, all with `DONT_KILL_APP`, so there is never a moment
  with no launcher entry. Choosing an icon other than the first opens the paywall without Plus.
- Consequences: some launchers take a few seconds to redraw, and some drop the icon from the
  home screen when its alias changes. Deep links and the push service are on the activity itself
  and don't move.

## D-0259 — How the best of both designs (D-0248) lands on Android

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (under D-0248)
- Context: D-0248 keeps NSH's design where it is Songbird's own and the platform's where NSH only
  imitated a control. M4 had to say which Material 3 parts replace NSH's drawn ones.
- Options considered: per element, as D-0248 says.
- Decision: Material's top app bar on every pushed page, with NSH's `ArrowLeft` and Back calling
  the app's own navigation; `DropdownMenu` for long presses and choice rows (Material has no
  submenus, so Mute and Add to list open in place); `AlertDialog` for confirmations, the action in
  the destructive colour; the docked `SearchBar` for chat search; `ModalBottomSheet` (through
  `SBSheet`, which shows toasts above itself) without iOS's Done and Cancel bars, since a sheet
  closes by swipe, scrim or Back, and a committing action is a full-width button at the bottom;
  Material's floating button for New chat; segmented buttons and switches. NSH keeps the quiet
  chat rows, the lists capsule, receipt circles, bubble details, the floating composer and the
  call screen, in NSH's colours and icons.
- Consequences: the Android app looks like an Android app around Songbird's own content. Pages
  opened from an info page stack inside the info route with their own Back.

## D-0258 — A Play purchase counts once the core has redeemed it

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: Plus and Family are bought in Google Play (D-0178). Play says a purchase happened;
  Songbird's billing service decides what the account gets. Between the two, the app can be
  killed or offline.
- Options considered: treat Play's purchase as the plan; hand Play's token to the core and wait
  for its answer.
- Decision: the token goes to the core as `StorePurchase.Google(token)`. The purchase counts as
  finished only once the core has redeemed it, which the app tracks by a hash of the token on the
  device. A token not yet redeemed is handed to the core again whenever the plan state is read.
  The app acknowledges the purchase after redemption, as a fallback to the billing service's own
  acknowledgement. Prices come from each plan's base offer; no obfuscated account ids go to Play.
- Consequences: a purchase made offline or cut short is never lost and never shown as active
  before the server agrees. Testing needs the Play Console and a licence tester (owner).

## D-0257 — Android's composer camera is Songbird's own, and picked videos lose their metadata

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: MSG-50 asks for photos and videos taken in the composer that no other app touches.
  Android's usual way is the system camera intent, which hands the shot to a vendor's camera app.
- Options considered: the camera intent; Songbird's own CameraX surface.
- Decision: a full-screen CameraX surface of Songbird's own (preview, Flip, photo and video, with
  `camera-video`). The photo stays in memory. A vendor camera handed an output file can geotag it,
  keep a copy in the gallery or sync it to its cloud. Videos picked from the gallery are remuxed
  with `MediaExtractor` and `MediaMuxer`, which drops location, date and device, and renamed
  `video.mp4`; if the remux fails, the video isn't sent. Videos keep their resolution: iOS's 720p
  re-encode would need Media3 Transformer.
- Consequences: the camera needs the CAMERA permission, which the intent needed anyway because the
  manifest declares it. Large videos go up at full size until a re-encoder is chosen.

## D-0256 — Android's folder backups go through the system's folder picker, and restore asks where the backup is

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: the "Encrypted file" backup place (BK-*) writes to a folder the user picks. iOS uses
  iCloud Drive or Files. Android apps can't write outside their own storage without the Storage
  Access Framework, and the core writes to a path.
- Options considered: the core writing through a content URI; the core writing to the app's own
  folder, copied out by the app.
- Decision: the user picks a folder with the system's folder picker, and the grant is kept. The
  core writes to the app's no-backup folder; after each backup the app copies it into "Songbird
  backups" in the chosen folder (new chunks first, the manifest last, then removes chunks the core
  dropped). Turning backups off deletes both copies. Restore starts with "Your backup is in":
  Songbird's servers, a folder, Nextcloud or S3; a folder backup is copied in before restoring.
  iCloud Drive isn't offered.
- Consequences: a backup on the phone's own storage or a USB drive can be restored on a new phone,
  which iOS doesn't need to ask. The copy doubles the space while it runs.

## D-0255 — Android passkeys use the framework's Credential Manager

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: passkeys sign in and protect the account (SET-6, ON-*). The usual Android way is
  Jetpack's `androidx.credentials`, a new dependency that pulls in Play services for older phones.
- Options considered: `androidx.credentials`; the framework's `CredentialManager`, built into
  Android 14.
- Decision: the framework's `CredentialManager` on Android 14 and later. On older phones the
  passkey button is hidden and the PIN and recovery key remain.
- Consequences: no new dependency and no Play services. Passkeys need Digital Asset Links
  (`assetlinks.json`) for the relying party's domain on the server, which the owner publishes.

## D-0254 — Android's biometric unlock is a Keystore key that needs the user

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: the app lock (LK-*) and locked chats can open with a fingerprint or face. A plain
  `BiometricPrompt` success is a callback that a hooked process can fake, and it stays valid when
  someone enrols a new fingerprint.
- Options considered: the prompt's callback alone; a Keystore key that needs authentication and is
  checked by using it.
- Decision: an AES-GCM key in the Android Keystore that needs strong biometric authentication and
  is invalidated when a new fingerprint or face is enrolled. A match counts only if the key
  actually decrypts through the prompt's `CryptoObject`. If enrolment invalidated it, biometrics
  turn off with a toast and the passcode is needed. Android 9 and later only, strong biometrics
  only, through the framework's `BiometricPrompt`, with no new dependency.
  Locked chats ask through the same key.
- Consequences: a new fingerprint opens neither the app nor locked chats until biometric unlock
  is turned on again with the passcode. Face unlock that isn't "strong" on a phone isn't offered.

## D-0253 — Android's calls give libwebrtc the JavaVM through the core

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: calls on Android connected but carried no audio or video. libwebrtc's native half
  needs the JavaVM and the app's context, which it normally gets from its own `JNI_OnLoad`. That
  object is stripped from the core's copy of libwebrtc, because BoltFFI defines `JNI_OnLoad` too
  (D-0201), and BoltFFI keeps the JavaVM private. libwebrtc's Java half (its package renamed
  `livekit.org.webrtc` by LiveKit) wasn't in the app at all.
- Options considered: patch BoltFFI to share the JavaVM; a JNI entry of the core's own.
- Decision: the core exports one JNI method, `chat.songbird.app.calls.WebRtc.init(context)`
  (`crates/songbird-ffi/src/android.rs`, with the `jni` crate on Android only; LiveKit's
  own dependency, pinned at the version already in the lock file), which runs
  LiveKit's `initialize_android_context` with the calling JavaVM and the application context.
  The app calls it once at start. `scripts/build-core.sh` copies `libwebrtc.jar` from the same
  verified libwebrtc build next to the core, and the app depends on it as a file.
- Consequences: voice and video calls carry media on Android (checked on the emulator with a test
  peer: playout, recording, the peer's video and our camera). The Java half always matches the
  native half, since both come from one pinned build. If the call fails, the app logs "WebRTC
  setup failed" and calls stay silent rather than crashing.

## D-0252 — Android draws and reads QR codes with ZXing's core

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: Android shows QR codes (your link, linking a device, transfer, parental linking,
  safety numbers) and scans them. iOS uses Core Image and AVFoundation. Android's usual scanner is
  ML Kit, which needs Play services.
- Options considered: ML Kit; ZXing's `core` (Apache-2.0, plain Java); the core drawing codes.
- Decision: `com.google.zxing:core` 3.5.3 for both, on CameraX's frames: the scanner reads the
  luminance plane and tries again inverted for light-on-dark codes. It unbinds only its own
  camera use cases, so a call's camera stays bound.
- Consequences: no Play services, nothing leaves the phone. One small dependency in Gradle's
  verification metadata.

## D-0251 — Android calls are a self-managed ConnectionService with CallStyle notifications

- Date: 2026-12-07
- Status: accepted
- Decided by: agent
- Context: iOS rings through CallKit. Android needs calls to ring over the lock screen, to hold
  audio focus against the phone app, to show in the system's call surfaces, and to keep running
  with the screen off.
- Options considered: a plain foreground service and a full-screen notification; Telecom's
  self-managed `ConnectionService` with `CallStyle` notifications; Jetpack core-telecom.
- Decision: a self-managed `ConnectionService` registers each call with Telecom, and the call's
  notification is a `CallStyle` notification. A foreground service of type `phoneCall` runs while
  ringing and adds `microphone` and `camera` once answered or the camera is on (Android 11 and
  later); if Android refuses, it keeps `phoneCall`. `CallActivity` has its own task and shows only
  the call over the lock screen, so answering doesn't need the app lock; folding it asks the phone
  to unlock, then opens the app. Answer opens `CallActivity` so the microphone can be asked for;
  Decline and Hang up go through a receiver. When Telecom refuses an incoming call it is declined
  in the core, so the caller hears it. In the main app, a call shows above the app lock.
- Consequences: works at target 36. API 37 deprecates self-managed Telecom
  (`CAPABILITY_SELF_MANAGED`) in favour of `TelecomManager.addCall` and core-telecom, so a
  migration is due when the target moves.

## D-0250 — Android push is Web Push through UnifiedPush

- Date: 2026-12-07
- Status: accepted
- Decided by: agent (under D-0176)
- Context: D-0176 rules out Google services for push. Android needs something to wake Songbird
  when a message or a call comes in.
- Options considered: Firebase Cloud Messaging; UnifiedPush with Songbird's own payload; UnifiedPush
  as standard Web Push.
- Decision: UnifiedPush's connector (3.3.6). The distributor's endpoint and its keys go to
  Songbird's api through `core.setWebPush(url, p256dh, auth)`, the same Web Push registration the
  server already speaks, so no Android-only push path exists on the server. A push carries only
  "fetch your mail" (PROTOCOL §9): the app takes a short wake lock, the core connects and fetches,
  and shows what came under the notification rules; a ring becomes the call's notification. With
  one distributor installed it is chosen; with several the person picks on the Notifications page.
- Consequences: a phone without a distributor gets messages only while Songbird runs. Testing
  needs a distributor on a real phone (owner).

## D-0249 — The native wallpapers are named for the hue each one shows

- Date: 2026-12-06
- Status: accepted
- Decided by: agent
- Context: NSH names its nine wallpapers out of step with their tints: "Coral" is a blue and
  "Amber" a purple. VoiceOver and TalkBack read the name aloud, so a blind user is told the wrong
  colour. The native iOS app had renamed them by hand in `Tokens.swift`, which broke the token
  generator's drift test (CO-1).
- Options considered: keep NSH's names; rename only on iOS; rename in the generator.
- Decision: the generator (`tools/gen-tokens`) names them for their hues: Default, Sky, Iris,
  Rose, Meadow, Orchid, Indigo, Heather, Lagoon. The tints, their order and the stored index stay
  NSH's, so a chosen wallpaper doesn't change. NSH itself is frozen and keeps its names.
- Consequences: iOS, Android and desktop show the same names; a setting synced from NSH maps to
  the same tint. The drift and parity tests pin the new names.

## D-0248 — The native apps keep the best of NSH's design and the platform's

- Date: 2026-12-06
- Status: accepted
- Decided by: owner ("keep best of the two designs"; "I want the design to be very good")
- Context: M3 matches the iOS app to NSH, the frozen reference. An audit of NSH against the
  native app found differences of two kinds. Some are Songbird's own design; others are NSH's
  drawn copies of platform controls, made because NSH couldn't use UIKit.
- Options considered: copy NSH everywhere; keep the native app as it was; choose per element.
- Decision: choose per element.
  - The platform wins where NSH only imitated it: the system switch, segmented controls, system
    search, section-header insets in line with the rows' text, and list density (52pt rows).
  - NSH wins where it is Songbird's own design: the receipt circles under the latest message,
    chat rows without ticks or separators, the lists capsule with the Unread toggle, bubble
    details, the floating composer, and the call screen.
  - Where neither is better, the quieter one wins.
  - Colours and icons stay exactly NSH's (`PHX-features.md` §13–14).
- Consequences: each M3 design commit names which side it keeps. The audit's checklist is in the
  session notes; Android (M4) and desktop (M5) follow the same rule against their platforms.

## D-0247 — The native Registered device page has no "Messages waiting" row

- Date: 2026-12-06
- Status: accepted
- Decided by: agent
- Context: SV-3 lists "messages waiting" on the Registered device page. In NSH the row reads
  `Link.waiting`, which nothing ever sets but the reset to 0 (`apps/ui/src/backend/mod.rs:312`):
  it always says 0. The core has no such count to give: the delivery service hands a device its
  envelopes as soon as it connects and deletes them once acknowledged, and the session API
  exposes no mailbox length.
- Options considered: show the row with 0 as NSH does; add a mailbox count to the API and the
  core; leave the row out.
- Decision: leave it out. A number that is always 0 would tell a person their messages are all
  delivered when the app doesn't know that, against the no-inert-settings rule. The page keeps
  account, device, username, Reconnect, Show devices, "Forget on this device" and the device list.
- Consequences: if the delivery service ever reports what waits for a device that is offline, the
  row comes back reading that number.

## D-0246 — Location cards and the picker draw Songbird's own map tiles

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, MSG-18, BE-23; closes GAP-19 for iOS; supersedes D-0228)
- Decided by: agent
- Context: D-0228 left the card without a map because any map service would learn where
  someone is. D-0142 already gives Songbird its own OpenStreetMap vector tiles, which the NSH app
  draws, so a map no longer has to ask anyone else.
- Decision:
  - The core asks `/v1/maps/v1/<z>/<x>/<y>` unsigned (no account named) and decodes the tile.
    The app paints the shapes on a canvas with NSH's colours, line widths and label rules.
  - A location card shows a still map at zoom 15 with the pin. Tapping it opens a map that can
    be panned and zoomed. "Send a location" uses a fixed pin over a map the person moves.
  - "Open in Maps" still hands the place to the system maps app, and only on a tap.
- Consequences:
  - Only Songbird's server sees which tiles are fetched. It's the same server that carries the
    messages, and it can't tie a request to an account.
  - Outside the hosted region the server answers 204, and the map is just background.

## D-0245 — Touch targets follow each platform: 44pt on iOS, 48dp on Android

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, CO-8)
- Decided by: agent
- Context: CO-8 asks for a 48 minimum touch target, the NSH app's single number for every
  platform. 48dp is Material's minimum; Apple's Human Interface Guidelines set 44pt, and every
  system control on iOS (navigation bar buttons, list rows, the keyboard's keys) is built to it.
- Decision: the iOS app keeps 44pt as its minimum (`IconButton`, the call screen's corner
  buttons, the viewer's close and share); the Android app uses 48dp. Each matches the controls
  around it on its own platform, which is what makes a target easy to hit there.
- Consequences: CO-8 reads "the platform's minimum": 44pt on iOS, 48dp on Android, never less.

## D-0244 — iPhone voice notes are AAC, not WAV

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, BE-25)
- Decided by: agent
- Context: the NSH app records voice notes as 16 kHz mono WAV (`audio/wav`). The iOS app
  records AAC in `.m4a` (`audio/mp4`, mono, 24 kHz).
- Decision: keep AAC. A minute of 16 kHz WAV is about 1.9 MB; the same minute in AAC is about
  0.2 MB, which is less to upload, store and download on mobile data. Every receiver plays it:
  the NSH app plays voice notes through each platform's player (AVPlayer, Android's
  MediaPlayer, Media Foundation), and they all decode AAC. iOS plays NSH's WAV notes the same
  way.
- Consequences: voice notes from an iPhone are about a tenth the size. The waveform and length
  travel in the attachment's metadata, as before.

## D-0243 — The native app doesn't claim channel followers can't see each other

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, MSG-91)
- Decided by: agent
- Context: the NSH app's channel info and New channel say "Followers can't see each other"
  (`apps/ui/src/features/groups/info.rs:879`, `groups/mod.rs:232`). PROTOCOL §6.10 says the
  opposite: subscribers see each other's devices in the ratchet tree, as in any MLS group, and
  public channels aren't built (D-0065).
- Decision: the iOS app leaves the sentence out and shows the follower list as the core gives
  it. A privacy claim the protocol doesn't keep is worse than no claim.
- Consequences: the NSH app's copy is wrong. Fix it there only if `apps/ui` is ever unfrozen.
  Hiding followers from each other would need channels outside MLS's member list (D-0065 §4).

## D-0242 — Typing in groups goes pairwise, to small groups only

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, MSG-3, MSG-10)
- Decided by: agent
- Context: `PHX-features.md` shows "Someone is typing…" in groups. PROTOCOL §5.7's
  `TypingMessage` already has an optional group, but app-core only sent typing in 1:1 chats.
- Options considered:
  - an MLS application message to the group: stored on the server's group queue and it advances
    every member's ratchet, for something that should vanish;
  - **pairwise ephemeral messages to the group's member devices that already have a session**,
    chosen;
  - no group typing.
- Decision:
  - Member devices come from the group's own MLS state, with their accounts from the device's
    cache. No session is started for typing.
  - Groups of more than 64 member devices get none, and channels get none.
  - A receiver accepts a group's typing only from a device of that account in that group's MLS
    state.
  - `CoreEvent::Typing` names the chat.
- Consequences: members without a 1:1 session with the typist don't see them typing. Neither the
  server nor non-members learn anything new: the ephemeral lane already carries 1:1 typing.

## D-0241 — Locked chats open with the app passcode, not the phone's

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, MSG-65, MSG-78); supersedes D-0227's first point for
  locked chats
- Decided by: agent
- Context: D-0227 opened Locked chats with Face ID or the phone's passcode. Anyone who knows
  the phone's passcode, such as a partner or a family member, could then read them, and locked
  chats exist to keep exactly those people out. The NSH app and `PHX-features.md` (MSG-65,
  MSG-78) ask for the app passcode.
- Decision:
  - Locking a chat needs an app passcode. Without one, nothing changes and the user is told to
    set one in Privacy → App lock.
  - The Locked chats page asks for the app passcode. The core counts wrong tries and holds the
    waits, shared with the lock screen ("Too many wrong tries. Wait N seconds.").
  - With "Unlock with Face ID" on, Face ID opens the page too, as it opens the app. It is
    refused if the enrolled faces or fingers have changed since it was turned on.
  - With no passcode set, the page offers "Set a passcode".
- Consequences: the phone's passcode alone no longer reveals locked chats. Turning off the app
  lock leaves the chats locked until a passcode is set again.

## D-0240 — Group photos: a sealed blob in the group's own slot, the key inside the group

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, GAP-20)
- Decided by: agent
- Context: Groups had no photo. The NSH app says "Photos come with the media picker", and Edit
  group info mentions a photo it can't set. The protocol already names an `AvatarChanged`
  group update, but nothing sent or stored one. Received, it would have been taken for a new
  title.
- Options considered:
  - put the photo in the group's encrypted metadata (`/v1/groups/meta`): at most 16 KiB, too
    small for a photo, and nothing reads the metadata yet;
  - send it as an attachment: attachments expire and have fetch limits, so later members would
    find nothing;
  - reuse the profile avatar slot: it would replace the uploader's own photo;
  - **a slot per group, as profile avatars have one per account**, chosen.
- Decision:
  - The photo is sealed under a fresh 32-byte key, with the context `songbird.v1/group-photo`,
    and uploaded with `POST /v1/groups/avatar`. The server allows this only for devices whose
    role reaches the policy's "edit info". It keeps one current object per group (`gavatar`,
    in `RustFS` as `g/<id>`) and sweeps replaced ones after an hour, as with avatars.
  - The object's ID and key reach the members only inside the group, as an `AvatarChanged`
    update. Members accept it only from someone the roles let edit the info.
  - `POST /v1/groups/avatar/fetch` serves only the group's current photo, and only to the
    devices that may read its state. Opened photos are kept on the device, by object ID.
- Consequences:
  - The server learns that a group has a photo, its size and when it changed. It never learns
    the photo, and it already knows the group exists.
  - Members added later learn the photo the way they learn the title: from the next change.
  - A photo change can no longer be taken for a new title.

## D-0239 — The app clears its temporary folder at launch

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`)
- Decided by: agent
- Context: Some files are decrypted into `tmp` for a moment. That covers a file opened to share or preview, a video picked to send, a voice
  note being recorded, and an exported recovery key or account report. iOS clears `tmp` when it likes, which may be never.
- Options considered: delete each file when its share sheet closes (misses crashes and kills);
  **sweep the whole folder at launch**, chosen. Nothing in it is in use before the app runs.
- Decision: `TempFiles.sweep()` runs first thing in `didFinishLaunching`, off the main actor.
- Consequences: a file shared to another app was already copied by it, so nothing breaks.

## D-0238 — The notification extension joins the app as it is; decrypting in it waits

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, NT-3, GAP-4 and GAP-12 in part)
- Decided by: agent
- Context: The plan has the iOS extensions join the Xcode project as they are. GAP-4 has two
  halves:
  - the App Group preferences were never written;
  - the extension can't decrypt.
  Decrypting means opening the store from two processes. The app and the extension would share it, so the store moves into
  the app group's container. It needs a lock across processes and one delivery connection per device. All of it is security-critical, and none of it can be tried
  end to end while the development stack is down.
- Options considered: run the core in the extension now; **bring the extension in as it is,
  with the preferences mirrored**, chosen; leave it out until decrypting works.
- Decision:
  - `SongbirdNotify` compiles `apps/ios/NotificationService` and `NotifyRules` unchanged, Swift 5
    mode, in the app group. The NSH app's build uses the same files.
  - The app mirrors `notify.messages`, `notify.sound`, `notify.hide_content` and `notify.tone`
    into the app group whenever the settings change (`Notices.mirror`). This closes GAP-4's first
    half.
  - The app asks for APNs (`aps-environment: development`); a release profile says production.
  - The extension doesn't connect anywhere, so it doesn't read the proxy or server settings
    yet. When it fetches, it reads both from the app group, as the app does (D-0231, D-0235).
- Consequences: a push shows "Songbird / New message", silent when message notifications are off.
  Decrypting in the extension (a headless pass on a shared store with a cross-process lock) is a
  follow-up. A device build needs the push capability and the app group in the team's profile:
  the owner's Xcode account.

## D-0237 — GIFs: only the proxy's own media paths, sent as an encrypted photo

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, MSG-57)
- Decided by: agent
- Context: GIF search goes through Songbird's privacy proxy (`/v1/gifs/search`, `/trending`).
  The answer names media paths the device then fetches. A hostile or broken answer must not
  turn the device into a fetcher of arbitrary URLs.
- Decision:
  - The core accepts only `/v1/gifs/media/<[A-Za-z0-9-_.]+>` paths (`is_gif_media`). It fetches them
    unsigned from the api, with a 30 s deadline and a 15 MB cap.
  - Searches are at most 64 characters, offsets at most 4999.
  - A GIF picked is downloaded, then sent like any photo (`gif: true`): end-to-end encrypted, so the
    provider never learns who sent it to whom.
- Consequences: the GIF provider sees the proxy, never the device. Built-in stickers are
  emoji; installed packs' artwork is attached when sent. A received pack sticker still shows
  its emoji: `MessageBody.sticker` doesn't carry the artwork yet (a core follow-up).

## D-0236 — Nudge lines are this device's chat notices

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, MSG-8)
- Decided by: agent
- Context: The NSH app showed "You sent a nudge" and "<name> sent you a nudge" in the chat. A
  nudge travels on the attention channel and isn't a message.
- Decision: they're kept as chat notices in app-core's store (kinds 3 and 4, beside the
  security notices of D-0218), written when a nudge is sent or received, and shown as a quiet
  line. They don't sync and aren't backed up as messages.
- Consequences: another linked device doesn't show the line. That's acceptable for a transient
  signal.

## D-0235 — An account's server is fixed; another server is chosen before signing up

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, SV-1 to SV-4, BE-1)
- Decided by: agent
- Context: Songbird can run on a server someone runs themselves. An account, its keys and its
  groups live on the server it was made on, so switching servers under a live account would
  strand it.
- Decision:
  - Server connection shows the addresses read-only.
  - Before signing up, onboarding's "Choose a server" takes a domain, which gives `api.`, `ws.:443`, `billing.` and `content.`.
    Or it takes each address for a server laid out differently.
  - The addresses are checked: `https` (plain `http` only to this machine), host names, and
    `host:port`.
  - The core starts again on the new server and goes back to the old one if it can't.
  - The choice is kept in the app group (`server`), so the extension can use it.
  - Development builds always use the Mac's backend (D-0221).
- Consequences: moving an account between servers is not offered. It would be a migration,
  not a setting.

## D-0234 — The licences page is generated from what the app links

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, PL-12)
- Decided by: agent
- Decision: `apps/ios-native/scripts/gen-licences.py` writes `Support/licences.json` from three sources:
  - `cargo metadata` for the core's normal dependencies, for iOS, with each crate's LICENSE, COPYING and NOTICE texts;
  - libwebrtc's notices;
  - Lucide's.
  Identical texts are kept once. It's run again when the core's dependencies change.
- Consequences: the page lists what ships, not a hand-kept list.

## D-0233 — A support request attaches only the scrubbed log, previewed, with consent

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, PL-9 to PL-11)
- Decided by: agent
- Decision:
  - The core keeps a short local log (`applog.rs`) with its version at start.
  - A support request attaches the log only after its preview and an explicit yes. It attaches exactly the scrubbed text shown. Emails, phone numbers, usernames, IP addresses, ids,
    tokens, URLs, paths, numbers and quoted text become markers (`[email]`, `[id]`, `"…"`).
  - The request is end-to-end encrypted to support. An appeal names the account; other requests don't.
- Consequences: support sees what the user saw and approved, nothing more.

## D-0232 — StoreKit: no account token, finished only once redeemed, Apple's prices only

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, PL-1 to PL-6; follows D-0178)
- Decided by: agent
- Decision:
  - Purchases carry no `appAccountToken`: Apple knows the payment, never the account.
  - The signed transaction goes to the core, which redeems it with billing for anonymous tokens.
  - The transaction is finished only after that, so a redemption that failed (offline, server
    down) comes back from `Transaction.unfinished` at the next start.
  - Prices shown are only the App Store's (`displayPrice`), never a number in the app.
  - A subscription bought on a computer through the EU provider is shown and cancelled in the
    app.
  - Family seat links are shown and copied on this device only. They're never synced or logged.
- Consequences: a purchase can't be tied to an account by Apple, and none is lost to a failed
  redemption.

## D-0231 — The proxy is this device's, kept in the app group, never a silent fallback

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, SET-21)
- Decided by: agent
- Context: A proxy is about the network a device is on, and its address is a way around a
  block.
- Decision:
  - The proxy is a device setting, not a synced one. It's kept in the app group (`proxy`,
    and `proxy.last` to turn it back on), so the notification extension goes through it too.
  - With the proxy on, the core never falls back to a direct connection: it fails closed (D-0164).
  - A `songbird://proxy#…` link only fills in the field; the user turns it on.
  - Development builds refuse a proxy: their pinned LAN backend (D-0221) isn't reachable through one.
- Consequences: someone who is blocked can't set a proxy before onboarding (the NSH app had none
  either). That's a follow-up.

## D-0230 — Call video stays in the media layer, beside the core's call state

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, CL-6, CL-11 to CL-13; closes GAP-15 for the native apps)
- Decided by: agent
- Context: The core's call controller (`crates/session/src/calls.rs`) speaks to call media
  through an audio-only `Room` trait: who is in the room, mute, keys, data. The NSH app sent
  the camera, showed others' video and shared a phone's screen from its own backend
  (`apps/ui/src/backend/calls.rs`). The native shells had none of it.
- Options considered:
  - Video in the call state: a `video` flag per participant, frames through the session crate.
    Frames are not state. Every frame would go through the controller, and the trait every
    media backend implements would grow.
  - **Video in `LiveKitMedia`**, beside the state: chosen. The core keeps deciding who joins
    which room with which keys. The media layer that joined the room also sends the camera and
    hands back frames.
- Decision:
  - **Camera:** `set_camera` publishes the camera track (1280×720, VP8, simulcast, encrypted
    like the rest) the first time, then mutes or unmutes it. The app sends NV12 frames with
    their rotation (`send_camera_frame`); the camera is never turned in the app.
  - **Others' video:** `call_media` streams `Frame` (RGBA, with the rotation to show it at,
    camera or screen), `Off`, `Speaking` (who, and this device's level) and `Sharing`. Frames
    are the newest only, at most 24 a second. A full buffer drops a frame rather than queue it,
    and the app keeps one frame per feed.
  - **A track's frames end when it leaves the call.** `calls-media` ends a remote video's
    frame stream on `TrackUnsubscribed`, so a tile clears instead of freezing on its last frame
    (GAP-15, D-0189). The public `Event` enum is unchanged, so the NSH app still builds.
  - **A phone's screen** (D-0180): `share_screen(socket)` publishes a screen-share track,
    listens on a socket in the app group's container (mode 0600), and feeds the broadcast
    extension's NV12 frames into it. Either side stopping ends the broadcast and takes the
    track out of the call. The extension is the NSH app's, unchanged.
  - The app group `group.chat.songbird.app` joins the app's entitlements for it.
- Consequences:
  - The shells draw frames straight into views, never through their UI state.
  - The simulator can't share a screen: its app-group path is longer than a Unix socket
    allows, and ReplayKit doesn't broadcast there. Sharing is checked on a phone.
  - A device build needs the app group in the team's provisioning profile (the owner's Xcode
    account).

## D-0229 — Backups written to a folder land in Files

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`, BK-1)
- Decided by: agent
- Decision: a backup to "a folder on this phone" is written to `Documents/Backups`, and the app
  sets `UIFileSharingEnabled` and `LSSupportsOpeningDocumentsInPlace`. The file shows in Files
  under On My iPhone › Songbird, where it can be moved off the phone. The file is encrypted with
  the backup key either way.
- Consequences: Files shows the app's Documents folder; nothing else is kept there.

## D-0228 — A location card fetches no map

- Date: 2026-12-06
- Status: superseded by D-0246 (M3 of `PHX-plan.md`, MSG-18)
- Decided by: agent
- Context: Drawing a map tile in the chat would tell a map service where someone is, every time
  the chat is opened.
- Decision: the card shows the place's name and coordinates. "Open in Maps" hands them to the
  maps app (`MKMapItem.openInMaps`) only on a tap.
- Consequences: no map service learns a location unless the person chooses to open it.

## D-0227 — Locked chats and the app lock use the device's own check

- Date: 2026-12-06
- Status: accepted; superseded for locked chats by D-0241 (M3 of `PHX-plan.md`, MSG-7, SET-10)
- Decided by: agent
- Decision:
  - Locked chats open behind Face ID or the device passcode (`LAContext`,
    `deviceOwnerAuthentication`). The app lock uses that check or the app's own passcode, whose
    guesses and timing the core keeps.
  - If the lock's status can't be read, the app stays locked.
  - Locked chats stay out of the list and search.
- Consequences: no Songbird-specific secret is needed to open locked chats on a phone that
  already has a passcode.

## D-0226 — An avatar's colour comes from its id, the same on every platform

- Date: 2026-12-06
- Status: accepted (M3 of `PHX-plan.md`)
- Decided by: agent
- Decision: of the theme's eight avatar hues, an id (16 bytes) takes the one at its first eight
  bytes as a big-endian number, modulo 8. The Android and desktop shells use the same rule.
- Consequences: a person has the same colour on every device and app.

## D-0225 — Plans, Family seats, support, invites and the Plus gate on chat themes move into the core

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`; closes GAP-8)
- Decided by: agent (port of the NSH app's `backend/plans.rs`, on D-0126–D-0134 and D-0178)
- Context: The NSH app read the plan, sold it, filled Family seats, opened support tickets
  and showed invite codes through `backend/plans.rs`. The core had none of it, so the native
  shells had no plan to show and nothing to gate. GAP-8 in `PHX-plan.md` §15: the catalogue
  lists chat themes as a Plus feature, but nothing enforced it.
- Decision:
  - **The entitlement** (`GET /v1/entitlements`: level, last day, standing) is kept and shown
    as `plan_states`. It is read 5 s after the session opens and every hour after. A kept
    token is redeemed once its moment comes.
  - **Buying**: desktop checkout goes through billing with a random **subscriber secret** kept
    on the device. Billing never learns the account, and the api never learns the payment.
  - **Store purchases**: the shells hand the core `StoreKit` 2's signed transaction or Play
    Billing's purchase token (`use_store_proof`).
  - **Renewal**: this month's tokens are fetched blinded against the pinned token key (D-0224's
    `tokens.rs`). One is redeemed on the account and one is sealed into each Family seat. Next
    month's own token is kept and redeemed at a random moment of that month's first two days
    (D-0134).
  - **The plan after a redemption** is the redemption's own answer, shown at once. The api's
    entitlement snapshot catches up within its poll (1 s by default). A token already spent (a
    retry after a lost answer) is no error, and the plan is read instead.
  - **Family seats are registered when they're made, even before anything is paid**, with an
    empty box. In the NSH app, a seat made before the first payment answered 404 until the next
    renewal. Its member then read "no longer in the family". A member of an unpaid seat now
    reads "nothing yet" (`claim_seat` → `false`). The seat counts toward the five from the
    start. The server learns nothing new: it already held the seat's bearer hash once filled.
  - **Support tickets** are sealed to the support key. A release build trusts only the key it
    ships (`SHIPPED_SUPPORT_KEY`, filled at release). A development build pins the first key it
    sees, as with token keys. Each ticket keeps its own reply key on the device. An appeal
    attaches the account.
  - **Invites**: the link carries the account's ID, profile key and identity fingerprint in the
    fragment, so only the main phone makes one. Codes are made up to the allowance and their
    status is asked by hash.
  - **GAP-8**: `set_chat_theme` refuses any theme but the default unless the plan is Plus
    ("Chat themes come with Plus."). The check reads the plan the core last read, so it works
    offline. A theme already set stays when Plus ends: only setting a new one is refused.
- Consequences:
  - The shells show the plan, sell it, manage the family, open tickets and share invites
    through the core. They keep no plan logic of their own.
  - The headless test (`crates/songbird-ffi/tests/plans.rs`) runs the real api, delivery and
    billing on the stack, with no payment provider configured. It covers:
    - checkout and renewal refused in plain words;
    - a seat made, joined, emptied and removed;
    - a seat filled with a plan token issued as billing issues it, then claimed: Plus, and a
      theme allowed;
    - tickets opened, read and closed;
    - invites.
  - CI builds `songbird-billing` for it.
  - Not covered on the stack: the payment providers' own paths (Mollie, App Store, Play).
    They need sandbox accounts, and their webhooks need public URLs.

## D-0224 — Backups, restore, account recovery and the transfer move into the core

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: agent (port of the NSH app's `backend/backup.rs`, on D-0121–D-0125, D-0130,
  D-0134 and D-0165)
- Context: The NSH app backed up, restored and transferred through `backend/backup.rs` over
  `songbird-backup-format` and `songbird-backup-storage`. The core had none of it, and no way
  to recover an account on a new phone. The api's vault and blinded vault tokens were built
  (D-0121, D-0130) but no client of the core asked for them.
- Decision:
  - **The recovery key** is made the first time it's asked for and kept in the vault
    (`recovery_secret`). Everything a backup holds is encrypted under keys derived from it.
  - **Destinations**: Songbird's vault, a folder, Nextcloud (`WebDAV`) and S3 work now. iCloud
    Drive, Google Drive, `OneDrive` and Dropbox are listed with the reason they wait (GAP-7:
    Songbird's own sign-in with each service). Settings are checked before they're kept:
    `https` only, except a loopback address, and an S3 bucket name.
  - **What a backup holds**, in PROTOCOL §11.5's order:
    - the account: its ID, the account identity key's seed on the main phone, the record store's
      key, the username and the server's name;
    - the profile;
    - every synced record and every device-only setting (`d/<name>`);
    - every chat and message app-core keeps, with this device's files when "Include media" is
      on, read from a second connection to the store (D-0165).
    The records are synced first, so a backup and the account's records agree.
  - **The vault's passes** are asked of the api as this account, blinded, and checked against
    the token key: a release build trusts only the keys it ships; a development build pins the
    first key it sees and refuses any other (`tokens.rs`). Day passes are fetched a week ahead
    when backups go to the vault (D-0134).
  - **Scheduled backups** are checked a minute after the session opens and every ten minutes
    after, and run when the chosen period (a day, a week, a month) has passed. The progress,
    the last backup and the last problem are an `Observable` the screens follow. Each
    destination's last generation is kept, so an older backup there is refused (rollback).
  - **Restoring** verifies the whole backup before anything changes.
    - On a device with no account, the account is **recovered** first (PROTOCOL §4.11): the
      backup's account identity key signs this device in as the main phone, with the account's
      PIN if it has one. A backup from a linked device, or from another server, is refused.
      The record store's key comes back, so the records follow by sync; the vault marks the
      account recovered, and publishing then leaves its profile alone.
    - A recovered session never shares a blank profile or its own profile key before the sync:
      the account's come with it.
    - With an account, the backup must be the same account's.
    - Then: the records the server lacks, the device's own settings, every chat, message and
      file, and the groups joined again by external commit. The key becomes this device's
      recovery key, and backups go on where they were.
  - **The transfer** (PROTOCOL §11.7): the new phone listens and shows a code, the old one
    connects, both show the same six digits, and nothing is answered or applied before the new
    phone's user says they match (D-0125). The old phone sends a one-time backup with a
    hand-over, so the new phone recovers the account without a PIN.
  - **The FFI** gains the backup settings, the recovery key, `back_up_now`, `delete_backup`,
    `restore_backup`, the transfer's four calls, and the backup and transfer streams.
- Consequences:
  - The test harness runs the api with `[api.vault]` (its bucket on the stack's `RustFS`) and
    `[api.tokens]`.
  - Tests: `tests/backups.rs` on the compose stack:
    - backups to the vault (with blinded passes), a folder and an S3 bucket;
    - a mistyped key is refused;
    - a new phone restores from the vault: the account is recovered as its main phone, the
      messages, chat and profile come back, and it writes to and hears from a contact;
    - the folder's and the bucket's backups open too;
    - the transfer moves the account to another new phone once the digits match.
  - The iPhone shell needs a local-network usage description before the transfer runs there.
  - A records edit made right after registration could wait for the 30-second sync period; a
    backup no longer depends on that, but the delay is left as a follow-up.

## D-0223 — The core joins call links' calls, as the NSH app did

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: agent (port of D-0153's design)
- Context: M2 made, listed and revoked call links but couldn't join one's room. The NSH app's
  `backend/calls.rs` did, with the lobby, per-participant keys and sealed data from D-0153.
  The core's call controller had only 1:1 and group keys. The FFI also had no way to start a
  group call.
- Decision:
  - **Joining.** `Core::join_call_link(url)` (FFI `join_call_link`) asks app-core for a ticket.
    - The link's maker, or anyone when there is no lobby, joins straight in.
    - Otherwise the call waits in `CallPhase::Lobby` under a placeholder id. The core asks the
      lobby every 3 s until let in, when the room's id replaces the placeholder. A refusal ends
      the call with `EndReason::NotAdmitted`.
    - A revoked or expired link is `CallError::LinkGone`; a full lobby is
      `CallError::LobbyFull`.
    - The card gives the profile name.
  - **The maker** sees the lobby in `CallState.link.waiting`, read every 3 s, and calls
    `admit(handle, let_in)`. Each joiner gets the link's name, sealed (`LINK_NAME_TOPIC`, now in
    app-core beside the other topics).
  - **Keys.** Each device draws its own random sender key (`Keys::Link`):
    - it goes to each participant whose card arrived, in a Signal session to the device that
      card names, on `KEY_TOPIC`;
    - a received key is installed only when it came from the device the sender's card names. A
      key that comes before its card waits for it;
    - the key rotates on every join and leave (the next of LiveKit's 16 indexes), and the device
      sends with it a second later, as with group epochs.
  - **The data channel** of a link call isn't LiveKit-encrypted (`CallMedia::join`'s
    `encrypt_data`). Cards, the name and raised hands are sealed under the link key. A link
    call has no hello and no shared code.
  - **Participants** carry their card's `name` (unverified). `account` is set once their key
    came from their card's device, so the app names a contact by their contact name and anyone
    else by their card's name, marked unverified.
  - **Raised hands** (`set_hand`) work in every call: one byte on the encrypted data channel,
    sealed in a link call. A raised hand is sent again to each newcomer.
  - **The FFI** gains `start_group_call`, `join_call_link`, `admit`, `set_hand`, the lobby stage,
    the not-admitted end, and `CallInfo.link` and `hand`.
- Consequences:
  - Link calls aren't in the call history: it records a chat's calls, and a link has no chat.
  - Tests: `tests/call_links.rs` on the compose stack, with real LiveKit:
    - the maker joins straight in;
    - a stranger waits in the lobby and is let in;
    - each names the other by the account whose device sent the key;
    - audio decrypts both ways;
    - a raised hand and the link's name arrive;
    - someone turned away ends `NotAdmitted`;
    - a revoked link is `LinkGone`.

## D-0222 — Link previews are fetched through Songbird's content relay (GAP-2)

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: owner (choice: "Content relay"), agent (design)
- Context: GAP-2. Previews were cards made from the URL alone. PROTOCOL said apps build them,
  but no app fetched a page. A device fetching directly, as WhatsApp does, shows the site the
  sender's IP. A server fetching the page would read every link people share. The owner chose a
  Signal-style content relay.
- Decision:
  - **The relay.** `songbird-proxy` gains `mode = "content"` (`content.rs`, PROTOCOL §1.4). It
    takes one `CONNECT <host>:443` inside its own TLS:
    - only DNS names on port 443;
    - only when every address the name resolves to is public unicast. It connects to one of
      those addresses, never resolving again, so a second lookup can't redirect it;
    - each tunnel is capped at 30 s and 4 MiB, both settable within bounds;
    - nothing is logged.
    The test-only switch that lets tests reach 127.0.0.1 has no configuration key.
  - **The device.** The session's `preview.rs` fetches the first `https` link of a text:
    - through the relay named by `Endpoint.content_relay` (`content.<domain>` by default; the
      FFI's `CoreConfig.content_relay`);
    - with its own TLS 1.3 to the site against Mozilla's roots;
    - up to 3 redirects and the first 256 KiB of an HTML page, within 10 s;
    - reading the title and description from Open Graph, Twitter cards or `<title>`.
    `Core::link_preview(text)` gives the composer the card. `send_text` puts the same card in
    `Message.previews`, waiting up to 4 s for one the composer didn't fetch.
  - **When nothing is fetched:**
    - when "Link previews" is off;
    - with no relay named;
    - while a censorship proxy is set: the relay isn't reached through it, and the device
      doesn't go around the proxy.
  - **Recipients** show a card only for a link the text contains, so a sender can't present one
    link as another. They never fetch anything.
- Consequences:
  - Songbird runs a new service at `content.<domain>`. `deploy/proxy/README.md` has its
    configuration. The api and delivery are unchanged.
  - Previews carry no image yet. The schema's `image` (an attachment) stays empty until the
    app's attachment path uploads one with the message (M3).
  - Tests:
    - unit tests for the request parser, the address ranges, link choice, the head parser and
      redirects;
    - `services/proxy/tests/content.rs` runs the relay end to end: a page fetched, refusals,
      the byte budget;
    - `preview.rs` fetches through a real relay from a local site (a page, a redirect,
      non-HTML, an untrusted certificate);
    - with the LAN backend running, `dev_tls.rs` fetched a public page's preview through the
      relay, sent it, and saw it on the recipient's side.
  - The M6 security review should look at the address checks.

## D-0221 — Development TLS on the LAN, built as D-0215 decided

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`); builds D-0215
- Decided by: owner (D-0215, option A), agent (design)
- Context: phones testing against the Mac's backend need TLS (D-0215). The core trusted Mozilla's
  roots alone. `songbird_client::web_tls` already reads a build-time `SONGBIRD_DEV_CA`, but it
  adds that CA for every host. D-0215 rules that out: the CA is pinned to the endpoint.
- Decision:
  - **The CA and certificate.** `songbird-admin ca dev-lan --out target/dev-tls --ip <addr>`
    (rcgen on aws-lc-rs) makes the machine's development CA once. It is self-signed, may issue
    only end certificates (path length 0), and is name-constrained to private and loopback
    ranges. The command makes a 30-day certificate for the given addresses on every run.
    The keys are 0600 and the folder 0700, under `target/`, never committed.
  - **The servers.** `scripts/dev-app-backend.sh --lan` runs the command for en0's address (or
    `SONGBIRD_LAN_IP`). The api and delivery listen there with `[api.tls]` and
    `[delivery.tls]`. Delivery's `server_name` is the address, which the device's exporter
    signature binds. It writes `target/dev-tls/endpoint.json`.
    - Ports and the database can be set (`SONGBIRD_DEV_*`), so it runs beside another
      checkout's backend.
    - The api starts before delivery, because both define a new database's schema.
  - **The core.** `Endpoint.dev_ca` (PEM or DER) is taken only by a core built with the
    `dev-tls` feature. Without it, both `validate` and the TLS setup refuse it
    (`EndpointError::DevCa`).
    - With it, the api, billing and delivery addresses that are private IP addresses are
      checked against the development CA alone. Every other name is checked against Mozilla's
      roots alone (`tls.rs`, a rustls verifier over two `WebPkiServerVerifier`s).
    - The api and delivery must be private addresses, over TLS, with no proxy. Delivery is
      reached over TLS even on loopback when a CA is set.
    - Plain connections stay limited to this machine.
  - **The builds.** `SONGBIRD_DEV_BACKEND=target/dev-tls scripts/build-core.sh ios|android`
    turns on `dev-tls` and bakes the endpoint in (`SONGBIRD_DEV_ENDPOINT`).
    `SongbirdCore.devConfig(dataDir, media)` gives it to the shells, which use it before
    Songbird's public servers. Any build without the feature answers `nil`.
- Consequences:
  - The FFI's `CoreConfig` gains `dev_ca`.
  - Tests:
    - unit tests check the CA's constraints and the verifier's routing (another address,
      another CA, a public name signed by the development CA: all refused);
    - `dev_tls.rs` runs the real api and delivery over TLS on the stack: two cores register,
      exchange a text and a file, and a core without the CA is refused. It runs in CI's core
      job with `--features dev-tls`.
  - Calls against a LAN backend use LiveKit's own connection settings, which this doesn't
    change.
  - `web_tls`'s `SONGBIRD_DEV_CA` stays for the NSH app, which is frozen.

## D-0220 — The core drops the IP setting, and retries a leave's commit

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: agent, following D-0177 and D-0214
- Context: two loose ends of M2. First, the session's settings still stored
  `protect_ip_in_calls`, an NSH-era toggle that nothing read. D-0177 already turned it into a
  plain statement in the app: every call's media goes through Songbird's call server, so nobody
  in a call sees anyone else's IP. Second, D-0214 left a leave's commit unretried: it runs once,
  on receipt, and its error (a 429 from the per-device commit budget, or no connection) was
  dropped.
- Decision:
  - **The IP setting goes.** `AppSettings` loses `protect_ip_in_calls`, in the session and in
    the FFI. The settings screens (M3) show D-0177's statement and store nothing. A stored
    `s/protect_ip` key is ignored. Forcing relay-only ICE through TURN would hide the IP from
    the SFU node, but not from Songbird's own TURN, and costs latency. It's not offered.
  - **A leave's commit is retried.** openmls keeps a received `SelfRemove` among the group's
    pending proposals until a commit takes it in. app-core's `commit_pending_all` commits every
    group's pending proposals. It runs after each reconnect's flush (`flush_queued`, in app-core,
    so the NSH host gets it too) and on the core's 60-second tick. It stops at the first network
    failure. A group with nothing pending costs one store read.
- Consequences: no change on the wire or in what members accept. Two members retrying the same
  leave race as any two commits do: the server takes one, and the other device's proposal is
  gone once it processes that commit. The stack test can't force a 429, so the retry path is
  checked by the existing leave tests running it on every reconnect, not by a failure.

## D-0219 — Uploads show how far they've gone, and go on after a reconnect (GAP-24)

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: owner (direction: every §15 gap implemented), agent (design)
- Context: GAP-24. The NSH app's upload ring (Sending %, Paused, Resume) was never fed. The PHX
  core also had a bug the ring would have shown. A file message sent without a connection
  stayed in app-core's pending media, and on reconnect the core flushed only texts and group
  messages (`flush_queued`). Such a message stayed "Sending" for good. `media.rs` claimed the
  outbox finished it.
- Decision:
  - **Counting bytes.** The core's HTTP client hands a request body to hyper in 64 KiB frames
    and counts each frame as it goes (`Request::on_progress`). Through the proxy the count
    comes once, when the answer is in.
  - **app-core.** `Net::upload_progress` defaults to the plain upload, so the NSH app's host is
    unchanged. `attachments::upload_with` adds the parts already sent. `UploadJob` tells its
    file's index, the message's file count and its size.
  - **The session.** `uploads` is an Observable of `Upload` (message, file, files, sent, size,
    paused), changed once per percent. A file message enters when its upload starts. It
    leaves when the message is sent or fails. Without a connection it stays, paused.
  - **Resume.** Every connect starts the pending file messages again, off the actor, each from
    the file it stopped at. `resume_uploads` does the same at once. A message already uploading
    isn't started twice.
- Consequences: the FFI has `uploads`/`upload_lists` and `resume_uploads`. Cancelling an upload
  isn't offered: deleting the message is the way to stop one, which app-core already does. A
  unit test checks the byte count against a local server. `services.rs` checks a 400 KB file
  showing in `uploads` and leaving it once sent. The paused path is unit-tested only: the stack
  test has no way to drop one device's connection.

## D-0218 — Security notices: chat lines kept on the device, account alerts always (GAP-3)

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: owner (direction: every §15 gap implemented, no inert settings), agent (design)
- Context: GAP-3. app-core queues key-transparency and device-list notices (D-0168:
  `NewDevices`, `ListNotInLog`, `Fork`), but the PHX core never took them. In the NSH app the
  "Security notifications" switch changed nothing. Two more things kept a linked device from
  noticing its own account's new devices:
  - the session opens app-core with no system key, so the server's signed `DeviceListChanged`
    is dropped. That was already so in the NSH app; pinning the system key is left open;
  - a linked device sent its sync copies only to the own devices it had stored (none, just
    after linking), and a device mismatch on them was never refreshed.
- Decision:
  - **Chat lines.** A contact's new devices become a line in your direct chat with them, only
    while Security notifications is on. A device list the key log doesn't vouch for becomes a
    line whatever the setting: it may mean the server lies about someone's devices, and no
    switch should hide that. A line goes only into a direct chat that already exists, as in the
    NSH app.
  - **Where lines live.** Migration 12 adds `chat_notices` to app-core's store (chat, time,
    kind, count), keeping the newest 100 per chat. They are this device's own: never sent or
    synced, and removed when the chat is cleared or deleted. The conversation carries them in
    `notices`, from its oldest loaded message on. The screen places them by time.
  - **Account alerts.** This account's own new devices and a key-log fork are always
    `CoreEvent::Security`. A fork also stays in `key_log_forked` for the session.
  - **When.** The views loop takes the notices on each rebuild: after any change, and every
    minute.
  - **Own devices.** `send_own` fetches this account's list when none is kept. When the server
    reports a mismatch, it fetches the list again and retries once, as ordinary sends do. So a
    linked device gets its sync copies to a new device right, and notices that device.
  - **Also.** Deleting a message or a chat now deletes its RSVPs (D-0217 left them).
- Consequences: the wire is unchanged, and the store gains one table. The NSH app keeps its own
  `show_notices`, and its sync copies now reach a newly linked device. `linking.rs` checks a
  new laptop's copy reaching the desktop, Ben's chat line, and the desktop's alert. The store
  test checks the 100-line cap and clearing. Pinning the server's system key (so
  `DeviceListChanged` and "key packages low" work) is left for a later milestone.

## D-0217 — Event answers (RSVPs) are kept in app-core's store (GAP-16)

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: owner (direction: every §15 gap implemented), agent (design)
- Context: GAP-16. In the NSH app, answering an event never left the device. The content schema
  already defines `Rsvp` (an event reference, going/maybe/declined, a counter; validated in
  `songbird-content`), but app-core neither sent nor applied it. `PHX-plan.md` expected no store
  change. Keeping each person's answer needs one.
- Decision:
  - **Store.** Migration 11 adds an `rsvps` table: author, id, responder, answer, counter. Each
    person's last answer wins by their counter, as reactions do.
  - **app-core.** `rsvp` sends the existing message and applies it here through `own_event`. A
    received answer is kept only for an event of that chat, with a known answer and a newer
    counter, and it emits `Received::RsvpChanged`. Deleting an event deletes its answers.
  - **Session.** `MessageBody::Event` carries the counts and this account's answer.
- Consequences: the wire is unchanged, and the store gains one table, migrated forward. The NSH
  app opens the same store, and its `Ok(_)` arm ignores the new event. `services.rs` checks
  answers reaching the event's author, the last answer winning, and a non-event refused.

## D-0216 — Moderators delete others' group messages for everyone (GAP-22)

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`); supersedes D-0213
- Decided by: owner (direction: every gap in `PHX-features.md` §15 implemented), agent (design)
- Context: D-0213 left GAP-22 for an owner decision. Recipients took a `Delete` only from the
  message's author. The owner's direction, relayed by the PHX coordinator, is to close the
  core's gaps in M2. The roles already define the cell: `Roles::may_delete_others` lets
  moderators and above delete others' messages (clients only, like pins). The NSH app shows
  "Admins can delete others' messages" as fixed by the protocol.
- Decision:
  - **Sending.** app-core's `delete_member_message(group, author, id)` sends the existing
    `Delete` for someone else's message of that group, when this account's role allows it. The
    core checks first, so it can refuse in words. `GroupInfo.may_moderate` tells screens when to
    offer it.
  - **Receiving.** A `Delete` from someone other than the author is taken only in a group, only
    for a message of that group, and only when the sender's role there allows it. The same
    roles check the pin path runs. Anything else is dropped, as before.
- Consequences: the wire format is unchanged (the same `Delete` message). What recipients
  accept widens to the protocol's moderators, so the M6 security review should look at this
  rule. `group_admin.rs` checks both sides against the stack: an admin's delete reaches
  everyone, and a member's is refused.

## D-0215 — Phones test against a LAN backend over development TLS, never plain HTTP

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`); built later in M2, before phone testing needs it
- Decided by: owner
- Context: a phone testing against a development backend on the Mac's LAN address is refused,
  because `Endpoint` allows plain connections only to this machine (loopback). PHX-M1 asked how
  phones should reach a LAN backend.
- Options considered:
  - (A) Development TLS on the LAN: a per-machine development CA, a certificate for the Mac's
    LAN IP, the api and delivery serving TLS, and development builds trusting that CA for that
    endpoint only.
  - (B) A development-only Cargo feature allowing plain HTTP to RFC1918 addresses.
- Decision: (A), the owner's choice ("Dev TLS on the LAN", the recommended option).
  - The CA's key and the LAN certificate are made per machine under `target/` and are never
    committed.
  - The api and delivery serve TLS on the LAN with that certificate.
  - Development builds trust that CA only for that endpoint. It is pinned to it, not added to
    the platform's trust store, and doesn't apply to any other host.
  - No build has a plaintext path. Plain connections stay limited to this machine (loopback),
    as now.
- Consequences: `Endpoint::validate` keeps refusing plain HTTP to anything but loopback. The
  endpoint gains an optional development CA that release builds never carry. The local stack
  scripts gain making the CA and certificate. The phones' development builds take the CA from
  the build, not from the repository.

## D-0214 — A member's leaving is committed with the roles it changes

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: agent
- Context: M2's stack test of leaving a group found that an admin's or owner's leave was never
  committed. When a member leaves (a `SelfRemove`), the device that receives it commits it at
  once, with no role needed (§6.7). The roles rule (`songbird_groups::roles::authorize`, run by
  the server and by every member) refuses roles that still name an account no longer in the
  group, and refuses a group left without an owner. app-core's `commit_pending` committed the
  leave with the roles unchanged. Every such commit got 403 ("role"), and app-core dropped the
  error. The leaver stayed in everyone's tree. This happens in the NSH app too.
- Options considered:
  - Change the roles rule so that it drops a leaver's entry itself. That changes what the server
    and every member accept. It is a protocol change, and the M6 review covers it.
  - Have the committer send the roles the rule already asks for. The rule's own doc and tests
    describe exactly that: "a departed account's entry may be dropped by whoever commits its
    departure", and, with no owner left, "the committer names the next owner(s), from the
    highest role that remains".
- Decision: the second. `commit_pending` drops the entries of accounts with no device left in
  the group. When no owner remains, it names one heir: the remaining account with the highest
  role, the lowest account ID among equals, so every member that commits the leave names the
  same one. If the roles are unchanged (a plain member leaving), the commit is as before.
- Consequences: no change on the wire, in the store or in what anyone accepts. A unit test
  checks the new roles against `authorize`. `group_admin.rs` checks an admin leaving against
  the stack. Errors from `commit_pending` are still dropped when it runs on receipt (a 429 from
  the server's per-device commit budget, for one). The leave is then committed with that
  member's next commit, or by another member. PHX-M2.md lists retrying it as a follow-up.

## D-0213 — Admins deleting others' messages (GAP-22) waits for an app-core rule

- Date: 2026-12-06
- Status: superseded by D-0216 (the owner asked for every §15 gap to be closed)
- Decided by: agent
- Context: GAP-22. The NSH app shows "Admins can delete others' messages" but never uses it.
  app-core's receiver takes a `Delete` only from the message's author
  (`messenger.rs`, `Kind::Delete`: `author != *account` is dropped).
- Options considered:
  - Send the delete anyway from the core. Every recipient drops it, so it would be a button that
    does nothing: refused by the no-mocks rule.
  - Change app-core's receive rule: take a group delete from an admin when the group's policy
    allows it. The wire stays the same, but what a recipient accepts changes. `PHX-plan.md`
    says nothing changes on the wire or in the store, and the M6 security review covers what
    the core accepts.
- Decision: not in M2. The core offers delete for everyone on this account's own messages only,
  as the NSH app does. The app-core rule is an owner decision. PHX-M2.md lists it.
- Consequences: the permission stays visible but unused, as in the NSH app, until the owner
  decides.

## D-0212 — Deleting the account erases it by emptying the vault first

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: agent
- Context: `delete_account` (main phone) and `forget_this_device` (a linked device logging
  itself out) must leave nothing readable. The store's file may still be open on the actor's
  thread when the session closes.
- Options considered:
  - Wait for the actor's thread to end, then delete the files. A task still holding the actor
    would make this hang.
  - Empty the vault (one write), then remove the store's files. Chosen.
- Decision: `Core::erase_here` closes the session (calls, delivery, actor handle) and clears
  the observables. `Vault::clear` writes an empty vault, which takes the store's `SQLCipher` key
  with it. Then the store's files are removed. The core stays up with no account, so the device
  can register or be linked again.
- Consequences:
  - On Unix, a file still open is unlinked at once and is unreadable without its key.
  - On Windows (M5) the delete may fail while the file is open. The data stays unreadable
    either way, and M5 removes what is left at the next start.

## D-0211 — The call history is the core's, recorded from the call state

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: agent
- Context: the NSH app logged calls in its UI state (`CallState::history`, D-0183). In PHX, the
  call controller is in the core and three UIs read it.
- Decision:
  - A recorder follows the core's `CallState` observable. When a call ends it keeps a
    `CallRecord` (call, chat, group, video, direction, time, seconds) with the NSH app's rules:
    - a missed call;
    - declined counts as incoming;
    - busy, declined by them or no answer count as outgoing;
    - failed before connecting counts as failed;
    - a call answered on another device isn't logged here.
  - Up to 300 records, in the store's `app.call_history` (device-local, as in the NSH app), and
    in the `call_history` observable.
- Consequences: the history is per device. Link calls join the history when M3 brings joining
  a link's room.

## D-0210 — Notification rules decided in the core

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: agent
- Context: NT-1. The NSH app decided notifications in `features/notify.rs`, on the UI side.
- Options considered:
  - Each shell decides, three times over.
  - The core decides and hands the shell a notice. Chosen. The iOS NotificationService
    extension can't run the core, so it keeps mirroring the same rules from the App Group
    preferences (NT-3, M3).
- Decision:
  - `notify::decide` is the NSH app's rule set, with its tests.
  - The inbox's hooks turn a message from someone else, or a reaction to this account's
    message, into a `CoreEvent::Notice` (chat, kind, title, body, silent, tone). This closes
    GAP-21: the NSH app had the rule but nothing produced the event.
  - An incoming call (the call observable reaching `Incoming`) becomes a notice too.
  - The app says when it comes to the front (`set_app_focused`). The open chat is the
    conversation observable's.
  - A locked chat notifies as hidden content does: "Songbird" and "New message".
  - The badge is `badge()`: unread messages in chats that aren't muted, archived or channels.
- Consequences: supervision's quiet hours (parental rules) aren't in M2's scope. They join with
  supervision.

## D-0209 — The account's profile and profile key reach its linked devices through the records

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: agent
- Context: the NSH app never gave a linked device the account's profile key, its own profile,
  or its username:
  - The server keeps only the username's hash.
  - The provisioning message has no field for them.
  - A desktop with a key of its own would seal its messages with that key. Contacts would store
    it and then fail to open the profile.
- Options considered:
  - A field in the provisioning message: a wire change, which `PHX-plan.md` rules out.
  - Leave it as the NSH app did: profiles break once a desktop writes.
  - Two synced records, sealed under the storage key that only the account's devices hold.
    Chosen.
- Decision:
  - `a/profile` holds the account's own profile as JSON (name, about, status, username,
    photo). `a/profile_key` holds the profile key (hex).
  - The main phone writes them when none are recorded. Any device writes them when the profile
    changes or the key rotates (narrowed audiences, a block).
  - A device that syncs a changed one adopts it: the key goes into app-core's `profile_key`
    secret, and the profile into the observable and the store.
  - A linked device never writes the key it drew at creation.
  - The NSH app applies only the `s/` keys it knows and reloads `k/` and `c/`. It ignores
    `a/`, so an account shared during the move isn't harmed.
- Consequences:
  - Until its first sync, a just-linked desktop seals with its own key. The sync runs when it
    connects, before anything a user would type.
  - The linking test shows the desktop's message leaves Ben's view of Ana's profile intact.

## D-0208 — The desktop is linked by the phone; it never registers

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`; the owner's direction)
- Decided by: owner (direction), agent (design)
- Context: the owner: "the desktop doesn't register; the phone links it, as WhatsApp does."
  The NSH app's `backend/link.rs` is the protocol (PROTOCOL §4.6).
- Decision:
  - **On the desktop:**
    - `link_code()` opens a provisioning channel and gives `SONGBIRD:LINK:<channel>:<key>`, the
      QR code.
    - `accept_link()` waits for the sealed message, checks the server's name, and makes the
      device's keys. It proves them with Ed25519, `XEdDSA` and the confirmation tag, then
      links.
    - An account with a second factor answers `NeedsFactor`. The desktop then gives the PIN
      (`link_with_pin`) or a passkey's assertion over `link_passkey_challenge()`
      (`link_with_passkey`). The shell does the passkey ceremony, as on iOS and Android.
    - On success it keeps the account in the vault and opens the session under the account's
      storage key.
  - **On the phone:** `link_device(code)` gets a link token and seals the provisioning message.
    It waits for the new device, pending, and checks the confirmation tag. Then it has app-core
    sign the device list naming it, so app-core keeps that list as the account's own.
  - **The device list:** `devices()`, `rename_device()` (a label on this device), and
    `remove_device()`, which signs a list without that device and rotates the storage key when
    the phone is left alone.
  - **The keys:**
    - A linked device's X25519 identity is the key its link request proved (vault item
      `device_identity`). The NSH app drew a second, unrelated key for app-core's identity, so
      the list named one key and the sessions used another.
    - A linked device holds no account identity. It publishes its keys and key packages, but
      no device list and no profile.
- Consequences:
  - `register` stays for the phone.
  - The linking test covers the code, the link, both devices getting a message, the phone
    seeing what the desktop sent, a PIN-gated second desktop, logging out, and removal.

## D-0207 — What a screen shows when a command fails

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: agent
- Context: the screens show the NSH app's own words: its `explain` of the server's answers, and
  its checks of what was typed.
- Decision:
  - `CoreError::Invalid(&'static str)` is a check the core makes before anything leaves.
  - `CoreError::Refused(String)` is the server's answer in the NSH app's words
    (`answers::explain`).
  - They cross as `CoreFailure::Rejected { reason }` and `CoreFailure::Explained { message }`.
- Consequences: no screen invents its own error text for what the core already knows.

## D-0206 — Long work off the actor

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: agent
- Context: the `Messenger` is one actor on its own thread (D-0195). Uploads and downloads take
  seconds. app-core's `Net` futures aren't `Send`, so they can't move to the runtime as they
  are.
- Decision:
  - The actor prepares (`prepare_files_in`, `next_upload`) and finishes (`uploaded`,
    `finish_media`, `keep_file`).
  - The transfer itself runs in `spawn_blocking` with `block_on` on the runtime's handle. A
    network failure leaves the message for the outbox; any other failure abandons it.
  - Background tasks (the views refresher, the call watcher) hold a `WeakActor` and a
    `Weak<Records>`, so they don't keep a closed session alive.
- Consequences: a 100 MB file never holds the actor. Sending and receiving go on during an
  upload.

## D-0205 — The NSH app's record formats, kept as they are

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: agent
- Context: settings, chat state, contacts, stars and groups sync as records (songbird-sync,
  sealed under the account's storage key).
- Options considered:
  - A new schema for PHX.
  - The NSH app's keys and values, byte for byte. Chosen.
- Decision: the core reads and writes the NSH app's records as they are:
  - `s/<setting>`;
  - `c/<chat hex>/state` (`a=;p=;m=;u=;f=;t=;l=`);
  - `c/<ui id>/stars` and `c/<ui id>/nudges`, where the ui id is the NSH app's
    `u64(bytes[..8]) | 1<<63`;
  - `k/<id>` holds `{name, username, notes, groups}`;
  - `g/<group hex>`.

  Device-only state (drafts, locked chats, names, the call history, device names) stays in
  the store under `app.*`.
- Consequences:
  - An account used by the NSH app and the native app during the move shares its settings and
    state.
  - The NSH-specific ui id stays in two record keys until M6 retires the NSH app.

## D-0204 — The screens' state as observables, rebuilt from the store

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`; D-0190's snapshot plus a stream)
- Decided by: agent
- Context: three UIs read the same state.
- Options considered:
  - Each screen fetches when it appears and on events.
  - The core keeps each screen's state as an `Observable` and rebuilds it after changes.
    Chosen.
- Decision:
  - `Views` holds the chat list, the open conversation, settings, profile, saved contacts, the
    sync problem and the call history.
  - Anything that may change them calls `touch()`. One rebuild runs per 40 ms burst, on the
    actor, plus one every 60 s, when mutes and statuses end and disappearing messages go.
  - Through BoltFFI each crosses as a snapshot method and an `#[ffi_stream]` stream.
- Consequences: a burst of arriving messages rebuilds the list once. A screen subscribes at
  launch, before there is an account.

## D-0203 — The services' dependencies

- Date: 2026-12-06
- Status: accepted (M2 of `PHX-plan.md`)
- Decided by: agent
- Context: the services need group roles and policies, keys for linking, the synced records,
  JSON for the store's own records, and protobuf for reading stored message content.
- Decision: `crates/session` depends on:
  - `songbird-groups`, `songbird-keys` and `songbird-sync`: workspace crates the NSH app
    already used;
  - `serde` and `prost`: workspace dependencies already audited for app-core and the servers.

  No third-party crate enters either lock file. The FFI workspace's lock gains only the
  workspace crate `songbird-sync`, whose dependencies (`aws-lc-rs`, `getrandom`, `prost`,
  `songbird-proto`, `thiserror`, `zeroize`) it already had.
- Consequences: `cargo deny` sees no new third-party crate.

## D-0202 — The native apps take `chat.songbird.app` now, not at M6

- Date: 2026-12-06
- Status: accepted. It replaces D-0193's "the phone shells use `chat.songbird.phx`… M6 switches
  them".
- Decided by: owner
- Context: the shells used `chat.songbird.phx` so they could sit beside the NSH app
  (`chat.songbird.app`) on the same phones. The owner doesn't want a codename on an installed
  app.
- Options considered:
  - Take `chat.songbird.app` now. Chosen.
  - Another temporary id until M6 (`chat.songbird.next`, `chat.songbird.native`).
- Decision:
  - iOS `Songbird` is `chat.songbird.app`, and its core framework is `chat.songbird.app.core`.
  - Android `applicationId` is `chat.songbird.app`, matching its namespace.
  - "PHX" stays as the plan's internal name in docs and branches.
- Consequences:
  - Installing the native app replaces the NSH app on a phone. Both apps are signed by the
    same team (iOS) and the same debug key (Android), so it installs as an update, and the
    NSH app's files stay in the container. The native core keeps its own files
    (`Songbird/songbird-vault.bin`) and its own vault key (`chat.songbird.vault`), so it never
    reads the NSH app's.
  - The NSH app, as the reference, now runs on the simulator or the Mac, or is reinstalled
    from `apps/ui` when it's needed.
  - APNs and FCM are set up once, for the final id (P08's push hosts, M3).

## D-0201 — The Android core: one `JNI_OnLoad`, and the C++ runtime linked in

- Date: 2026-12-06
- Status: accepted (M1 of `PHX-plan.md`)
- Decided by: agent
- Context: with call media in the phones' core (D-0194), `boltffi pack android` failed twice:
  - **A duplicate `JNI_OnLoad`.** BoltFFI's JNI glue defines it, and so does libwebrtc's
    `jni_onload.o`. BoltFFI links the core's archive whole, so both are pulled in.
  - **`dlopen` failed on the emulator** (`__vmi_class_type_info`). BoltFFI links the `.so` with
    the C driver and only `-lm -llog -ldl`. The static library can't carry webrtc-sys's
    `c++_static`, `c++abi`, `EGL` and `OpenSLES` into that link.
- Options considered (the clash):
  - `-Wl,--allow-multiple-definition`: it would also hide any other duplicate.
  - Patching BoltFFI's glue.
  - Removing the one object from a copy of the archive. Chosen.
- Decision:
  - `scripts/build-core.sh android` builds the core against
    `target/libwebrtc/android-arm64-release-core`. It is the verified archive (checked by
    `fetch-libwebrtc.sh`) with `jni_onload.o` deleted (`llvm-ar d`), and everything else
    symlinked. The NSH app's build still uses the original.
  - BoltFFI's `JNI_OnLoad` is the one that runs. libwebrtc's JNI setup (`webrtc::InitAndroid`,
    through webrtc-sys's `android.cpp`) is called when the first call is joined: M4, with the
    call screens.
  - `crates/songbird-ffi/boltffi.toml` passes `-lc++_static -lc++abi -lEGL -lOpenSLES`
    (`[targets.android.link] extra_args`). The C++ runtime is linked in, not shipped as
    `libc++_shared.so`.
  - The NDK's clang for API 26 is named for cc-rs (`CC_`/`CXX_`/`AR_aarch64_linux_android`), as
    D-0175 did for NSH.
- Evidence:
  - The `.so` needs only `libm`, `liblog`, `libdl`, `libEGL`, `libOpenSLES` and `libc`.
  - Only libc's `__cxa_atexit` and `__cxa_finalize` stay undefined.
  - The shell reaches Ready on the `songbird-pixel` emulator (Android 16, arm64).
- Consequences: an Android call fails until M4 calls libwebrtc's JNI setup. Joining a call
  before that is a known gap, not a crash at load.

## D-0200 — The phones' core ignores curve25519-dalek's AVX-512 advisory

- Date: 2026-12-06
- Status: accepted (M1 of `PHX-plan.md`)
- Decided by: agent
- Context: RUSTSEC-2026-0620 (published after M0): curve25519-dalek's AVX-512 backend can
  miscompute a scalar multiplication on an attacker-chosen point, in 1.1.0 to 5.0.0. The
  phones' core has two copies. 5.0.0 moves to the fixed 5.1.0. 4.1.3 has no fixed 4.x release,
  and arrives through `akd_core` and `ed25519-dalek` 2.x. The same lock refresh took the fixed
  `url` 2.5.9 (RUSTSEC-2026-0592) and `pin-project-lite` 0.2.19 (0.2.17 was yanked).
- Options considered: wait for akd to move to dalek 5; patch akd; ignore with a reason.
- Evidence: only the AVX-512 backend is affected. On 4.x it is built only with the nightly-only
  cfg `curve25519_dalek_backend="unstable_avx512"`; on 5.x only with `avx512` or AVX-512 target
  features. No manifest, `.cargo/config.toml` or build in the repository sets either. The
  serial and AVX2 backends are fine.
- Decision: `crates/songbird-ffi/deny.toml` ignores RUSTSEC-2026-0620 with that reason; review
  by 2027-03-06 or at akd's next release.
- Consequences: the root workspace's `cargo deny check` fails on the same three findings today
  (pre-existing, not from M1). It needs the same lock refresh and ignore, as its own change.

## D-0199 — The M1 gate: two cores against the real servers, as processes, in cluster mode

- Date: 2026-12-06
- Status: accepted (M1 of `PHX-plan.md`: "two cores exchange messages and a call with no UI")
- Decided by: agent
- Context: the gate must show the whole core working with no UI against the test stack.
- Options considered:
  - The api and delivery in the test process, like `tests/e2e`. Rejected: their crates are
    the server workspace's. And a test that builds servers from inside the phones' workspace
    would pull the whole server graph into its lock.
  - The servers as processes: the real `songbird-api` and `songbird-delivery` binaries, built
    from the root workspace, started by the test with generated configs. Chosen.
- Decision (`crates/songbird-ffi/tests/two_cores.rs`):
  - Three `songbird_session::Core`s (alice, bob, carol), each with its own data directory and
    vault key, and LiveKit media fed PCM (`AudioInput::Pcm`; there is no sound card in CI).
  - Fresh secrets per run (files mode 0600), and a SurrealDB database and Iggy stream of its
    own per run: the stack's database pins other secrets (registry pins), as the services' own
    live tests found.
  - Delivery runs as a **one-node cluster on Iggy** with node links over mTLS (a test CA from
    `rcgen`), and the api has `[api.send]`. That's the deployed shape. The api's 1:1 call route
    needs the send path for its contact check, and answers 503 without it, so
    `scripts/dev-app-backend.sh` can't place 1:1 calls.
  - The api starts first, then delivery: both define the new database's schema, which
    conflicts when done at once.
  - Covered:
    - registration with proof of work, and key publication;
    - a message with Delivered and Read receipts, and message requests;
    - a stranger's call, refused by the server (no contact proof) and never ringing;
    - a 1:1 call: ringing, answer, hellos verified to the other account on both sides, equal
      codes, and a 440 Hz tone heard both ways through the encrypted media;
    - busy, then hang-up ending the call on both sides;
    - a restart over the same vault keeping the account, messages and keys.
  - The settings come from the environment, named as the compose job names them. Without them
    the test skips, and `SONGBIRD_REQUIRE_STACK` makes a skip fail.
  - New dev-dependency: `rcgen` 0.14.10 (already in the root graph).
- Evidence: passes on this Mac (Apple silicon, the compose stack under Podman) in 8–10 s; four
  runs in a row all passed.
- Consequences:
  - A `core` job in `ci.yml` runs it on Ubuntu, with libwebrtc for linux-x64, after the ffi
    workspace's fmt, clippy and deny.
  - libwebrtc has never been built on Linux in CI before. That job is unverified until its
    first run, and its apt packages (GLib and libva headers) may need adding to.

## D-0198 — Calls: one controller in the core, media behind a trait

- Date: 2026-12-06
- Status: accepted (M1 of `PHX-plan.md`)
- Decided by: agent
- Context: the NSH app's `backend/calls.rs` mixed the call's policy with its UI and with LiveKit.
  The core must run calls without a screen (ringing from a push, M3) and in tests without a
  sound card.
- Options considered: link `songbird-calls-media` into `songbird-session`; or a `CallMedia` and
  `Room` trait in the session, implemented in `songbird-ffi`. Chosen: the trait.
- Decision:
  - `songbird_session::Calls` keeps one call at a time and its policy, carried over from NSH:
    - a ring only from an accepted 1:1 chat or a group;
    - never your own offer, and never an expired one;
    - busy while another call goes on;
    - ring timeouts (`RING_MS` calling out, the offer's own deadline coming in);
    - signed hellos checked against the account's device list (in 1:1, only the peer or our
      own account);
    - group epochs rekeying the room, with the new key used 1 s later.
  - Its state is an `Observable<Option<CallState>>`.
  - Media is `CallMedia::join(url, token, identity, keys)` returning a `Room` and its events.
    `songbird-ffi::media::LiveKitMedia` implements it over `songbird-calls-media`, with the
    microphone (platform audio) or PCM the process feeds.
  - A core without media (the notification extension, `CoreConfig.media = false`) still rings
    but can't join.
- Consequences:
  - `songbird-session` doesn't link libwebrtc, so the root workspace stays free of it (D-0194).
  - Android's libwebrtc needs its JNI setup before a call is joined. It's not done yet (M3,
    with the call screens): reaching Ready doesn't touch it.

## D-0197 — The core's HTTP client: hyper over rustls on aws-lc-rs, with deadlines

- Date: 2026-12-06
- Status: accepted (M1 of `PHX-plan.md`; LOCK-plan.md question 2)
- Decided by: agent
- Context: the NSH app used `NSURLSession` on Apple and its own stack elsewhere. Two code paths,
  and Apple's `URLCache` had to be turned off by hand (D-0188).
- Options considered:
  - `reqwest`: it brings its own TLS feature matrix and pulls in `hyper` anyway.
  - The platforms' clients through the FFI: two paths, with system caches.
  - `hyper` 1.x with `hyper-util` and `tokio-rustls` on aws-lc-rs: the stack the api already
    uses. Chosen.
- Decision (`crates/session/src/http.rs`, `net.rs`):
  - One client on every platform: Mozilla's roots (`songbird_client::web_tls`), never OpenSSL,
    and plain HTTP only to this machine.
  - Up to 4 kept connections per origin, for 30 s. A request that never left on a connection
    the server had closed is sent again on a new one.
  - Requests to Songbird's own hosts go through the proxy when one is set (D-0164).
  - Every request runs on the core's runtime, with a deadline:
    - API calls: 20 s plus the body at 32 KiB/s;
    - transfers: 60 s plus the body at 16 KiB/s;
    - a delivery send unanswered in 15 s reconnects.
  - Reads sent as POSTs are retried once (signed afresh) when they time out.
  - New `songbird-session` dependencies, all already in the root graph:
    - `hyper` (client), `hyper-util`, `http-body-util`, `tokio-rustls` and `bytes`;
    - `log` 0.4, as app-core uses;
    - dev: `rcgen`.
- Consequences: the phones and desktop share one network path with no system cache.
  Certificate pinning, if ever wanted, goes in one place.

## D-0196 — The vault: one sealed file under the platform's key

- Date: 2026-12-06
- Status: accepted (M1 of `PHX-plan.md`)
- Decided by: agent
- Context: NSH kept `storage.json` with each secret sealed on its own (D-0172), and everything
  else in the clear beside it. The core needs the account, the device and its seeds, the store's
  SQLCipher key and the endpoint before anything else opens.
- Options considered: each item in the Keychain or Keystore (two implementations, and Android's
  Keystore doesn't hold arbitrary secrets well); SQLCipher alone (its key must come from
  somewhere); one file sealed under a single platform key. Chosen: the file.
- Decision (`crates/session/src/vault.rs`):
  - `songbird-vault.bin` is `SBV1` | nonce | AES-256-GCM(vault key, items), with fixed AAD. The
    whole file is one box: not even the item count reads without the key.
  - The 32-byte vault key comes from the platform (`Platform::vault_key`):
    - iOS: the Keychain, AfterFirstUnlockThisDeviceOnly;
    - Android: a Keystore-wrapped key in no-backup files.
  - Changes go to a temporary file, flushed and renamed over the old one.
  - A file that doesn't open under the key is never overwritten: the key may be the wrong one
    for now (another key store, a restore).
  - The data directory is created owner-only (0700) on first launch.
  - Items:
    - `endpoint`, `account`, `device`;
    - `identity_seed` and `device_seed`;
    - `store_key`, the random SQLCipher key of `songbird.db`;
    - `published`.
- Consequences: one platform secret per app. The store's key never touches the platform's
  key store. Moving to another device is the backup's job (D-0120), not the vault's.

## D-0195 — The core's shape: one `Messenger` on its own thread, a two-worker runtime

- Date: 2026-12-06
- Status: accepted (M1 of `PHX-plan.md`)
- Decided by: agent
- Context: app-core's `Net` uses `async fn` in a trait through generics, so `Messenger` futures
  aren't `Send`. A multi-threaded runtime can't run them, and the FFI calls in from any thread.
- Options considered:
  - Make app-core's futures `Send`: a rewrite of app-core, and every store access behind a lock.
  - A `Mutex<Messenger>` with `block_on` per call: blocks FFI threads, and deadlocks if a
    callback reenters.
  - An actor: the `Messenger` on a thread of its own, with a current-thread runtime, taking
    jobs in order. Chosen.
- Decision:
  - The actor (`actor.rs`) runs on the `songbird-messenger` thread. Every store change happens
    in order there, and nothing else touches the store.
  - Its jobs' network work runs on the core's runtime (`Http::send` and the delivery client
    spawn there), so the thread mostly waits.
  - The core's runtime has 2 worker threads: a phone wants few wake-ups, not a thread per core.
  - The core is one per process (`Core::start`; the FFI refuses a second start). It starts at
    launch with or without a screen, and reports its life as an `Observable<Lifecycle>`:
    Starting, Ready, Failed (platform, vault, store) or Stopped.
  - State (account, delivery link, call) is in `Observable`s, as M0 found BoltFFI's streams
    refuse when full. Events go on a broadcast channel of 256, with `Lagged` telling screens
    to read again.
- Consequences: no lock around the store, and no reentrancy. A slow job delays the next one,
  so long work (proof of work, uploads) runs off the actor.

## D-0194 — `songbird-ffi` is a workspace of its own

- Date: 2026-12-06
- Status: accepted (M1 of `PHX-plan.md`)
- Decided by: agent
- Context: the phones' core links call media, and with it libwebrtc. That needs the vendored,
  patched `webrtc-sys-build` (`[patch.crates-io]`, D-0175), a `-ObjC` link flag for Apple
  targets, and a verified libwebrtc per target. In the root workspace that would put libwebrtc
  and its licence exceptions in every server build, and make every `cargo build --workspace`
  need `LK_CUSTOM_WEBRTC`.
- Options considered: keep it a root member (libwebrtc everywhere); split it out, as
  `apps/calls-media` and `apps/ui` already are. Chosen: split out.
- Decision:
  - `crates/songbird-ffi` has its own `[workspace]`, `Cargo.lock`, `deny.toml` (the root's
    policy plus call media's licence exception) and `rust-toolchain.toml` (the root's, 1.99.1).
  - Its `.cargo/config.toml` sets `-ObjC` and `target-dir = "../../target/ffi"`. Cargo reads
    that file from where it runs, so `scripts/build-core.sh` builds from the crate's directory.
  - The root lists it in `exclude`. `boltffi` left the root's workspace dependencies.
  - `scripts/build-core.sh` fetches the pinned libwebrtc per target (iOS device, iOS
    simulator, Android) and, for Android, builds AWS-LC's libcrypto for SQLCipher from the
    ffi lock's `aws-lc-sys` (`AWS_LC_LOCK`).
  - New dependency: `songbird-calls-media` (path).
- Consequences:
  - D-0193's "songbird-ffi in `cargo xtask ci fast`" no longer holds: the root's quality bar
    covers `songbird-session`, and the new `core` CI job runs the ffi workspace's fmt, clippy,
    deny and tests (D-0199).
  - Shared dependencies are resolved twice. Keep their versions in step when the root moves.

## D-0193 — CI builds the native apps; one macOS job

- Date: 2026-12-05
- Status: accepted (M0 of `PHX-plan.md`: "CI building Swift, Kotlin and GPUI")
- Decided by: agent, under D-0190's approved plan
- Context: D-0045 allowed only Ubuntu images. The iOS app builds only with Xcode, which runs only
  on macOS. Standard GitHub-hosted macOS runners are free for a public repository (D-0046), as
  Ubuntu's are. The larger macOS runners are billed even there.
- Decision:
  - `cargo xtask workflows` also accepts **`macos-NN`**, a standard image pinned by its major
    version. It still refuses `macos-latest`, `-large`, `-xlarge`, minor versions, self-hosted
    runners and label lists. Tests cover each.
  - Three new jobs in `ci.yml`:
    - `ios` (`macos-26`): builds the core for device and simulator with
      `scripts/build-core.sh ios dev` and BoltFFI 0.32.1 (`cargo install --locked`). It
      generates the project with XcodeGen 2.49.0 (the release zip, checked against its
      SHA-256) and runs `xcodebuild` for the simulator with `CODE_SIGNING_ALLOWED=NO`. It then
      builds `apps/desktop` on macOS (GPUI on Metal).
    - `android` (`ubuntu-24.04`): Temurin 21, BoltFFI, then `scripts/build-core.sh android`
      using the image's NDK. Then `gradle assembleDebug` with Gradle 9.9.1 and strict
      dependency verification.
    - `desktop` (`ubuntu-24.04`): GPUI's system libraries, then fmt, clippy `-D warnings`,
      `cargo test` and `cargo deny check` in `apps/desktop`, on its own Rust 1.100.0.
  - The new crates (`songbird-session`, `songbird-ffi`, `songbird-design-tokens`) and the
    generator's drift and icon tests run in the existing quality bar (`cargo xtask ci fast`).
  - Actions are pinned to commit SHAs: `actions/setup-java` v6.3.0 (`d1374f8…`) and
    `gradle/actions/setup-gradle` v6.4.1 (`8da46b5…`).
- Consequences:
  - Until the first push runs them, these jobs have only been checked locally. On this Mac:
    the same scripts, `xcodebuild` for the simulator, `gradle assembleDebug`, and the
    desktop's fmt, clippy, test and deny all pass. GitHub's runners have not run them yet:
    which Xcode `macos-26` ships, and whether its NDK and compileSdk 37.1 platform are
    present, show up on the first run.
  - macOS minutes are the slowest queue on GitHub. Keep one macOS job.

## D-0192 — GPUI passes the screen-reader gate on macOS, Windows and Linux

- Date: 2026-12-05
- Status: accepted. macOS and Linux were checked 2026-12-05; Windows on 2026-12-06, after the
  owner raised the Windows VM's disk limit ("Yes, raise it").
- Decided by: agent, under D-0190's gate ("GPUI must work with screen readers before desktop
  screens are built")
- Context:
  - The desktop is GPUI through `gpui-kit` 0.12.0 (gpui-pre 0.3.15, Apache-2.0). GPUI exposes
    roles, labels, states and actions through AccessKit 0.24/0.25 (MIT OR Apache-2.0) to
    NSAccessibility, UI Automation and AT-SPI. AccessKit starts lazily, on a screen reader's
    first request.
  - `apps/desktop/src/chats.rs` is the gate: a chat list and a conversation.
    - The list is a single-choice `ListBox` "Chats" (the chosen chat is the open one). Each
      row is a `ListBoxOption` whose name reads title, unread count, last message and time,
      with position, size of set, selected state, focus and
      click.
    - The open chat's title is a level-1 heading.
    - The messages are a `List` "Messages"; each reads author, time and text, so the side of
      the bubble never carries meaning (CO-10).
    - The composer is a text field "Message" with a "Send" button. Tab and Shift-Tab move in
      reading order.
- Measured:
  - **macOS 27.2.1:** `SONGBIRD_AX_CHECK=1 cargo run --example a11y_gate` reads the tree as
    VoiceOver does (NSAccessibility, in process) and presses "Climbing group" through
    `accessibilityPerformPress`. It finds AXList "Chats", the selected option (AXStaticText),
    AXHeading
    "Climbing group", AXList "Messages", the message "Mihai, 17:40: the wall opens at 10",
    AXTextField "Message" and AXButton "Send". Passed: `docs/reports/PHX-M0/macos-ax-check.log`.
  - **VoiceOver itself, macOS 27.2.1, 2026-12-06:** the gate was brought to the front with
    VoiceOver on, and VoiceOver's cursor was moved through it with VoiceOver's AppleScript.
    That setting was on for this run only, then set back. After each move, the check read
    VoiceOver's last spoken phrase. Transcript: `docs/reports/PHX-M0/macos-voiceover-speech.log`.
    - VoiceOver said "Chats list has keyboard focus", then each row with its place, e.g.
      "Climbing group, Mihai: the wall opens at 10, 17:40 group (2 of 3)".
    - After VO-Space opened the chat, it said "heading Climbing group" and "Messages list".
      It read each message with its author, e.g. "Mihai, 17:40: the wall opens at 10 group
      (2 of 2)", then "Message edit text" and "Send button".
    - **Found and fixed the same day:** VoiceOver didn't say which chat was open, and called
      rows "group". The list was `List`/`ListItem`, which AccessKit exposes as AXList of
      AXGroup. The selection was in the tree (AXSelected), but VoiceOver announces none on a
      group.
      - The chat list is now a single-choice `ListBox` of `ListBoxOption`s, which is what it
        is: one chat chosen, and that chat open. AccessKit exposes that as AXList of
        AXStaticText with AXSelectedChildren, as browsers do for an ARIA listbox.
      - On the same run, VoiceOver now says "Chats list 1 item selected. Climbing group,
        Mihai: the wall opens at 10, 17:40 (2 of 3)", enters the list on the open chat, and
        reads rows without "group".
      - AT-SPI reads it as "list box" with "list item"s, and the Linux check passes again.
        UIA keeps the same List and ListItem control types with SelectionItem, so the
        Windows check is unaffected; it wasn't re-run, because that VM is paused.
  - **Linux:** Ubuntu 26.04.1 VM in VMPal, GNOME on Wayland, Orca 50.2 running, AT-SPI
    2.60.4. `tools/atspi_check.py` reads the tree through AT-SPI as Orca does and clicks the
    row through the action interface. It finds the same elements and states, the chat list as
    "list box". Passed again after the fix: `docs/reports/PHX-M0/linux-atspi-check.log`.
  - **Windows 11 Pro 25H2:** build 26200.9974, ARM64, VMPal VM, Rust 1.100.0, with the
    patched `accesskit_windows`. `examples/uia_check.rs` reads the tree from another process
    through UI Automation, as NVDA and Narrator do, and opens "Climbing group" with
    `SelectionItem.Select`. It finds the same elements and states, with the heading's
    `HeadingLevel` 1. Passed: `docs/reports/PHX-M0/windows-uia-check.log`.
    - A selectable list item offers SelectionItem, not Invoke: AccessKit follows the UIA
      mapping of `aria-selected`, and turns `Select` into the row's click. The check uses
      Invoke where a control offers it, and Select otherwise.
- Found and fixed inside our tree (vendored, `[patch.crates-io]` in `apps/desktop`; each
  vendor folder has `SONGBIRD.md` with the diff, licences kept):
  - `accesskit_macos` 0.27.2: `Role::Heading` mapped to the string "Heading", not
    "AXHeading", so VoiceOver didn't announce the heading. It now maps to `AXHeading`, and
    the role description reads "heading". This is still wrong upstream on main.
  - `accesskit_windows` 0.35.2: there was no `UIA_HeadingLevelPropertyId`, so NVDA couldn't
    tell heading levels. It is now added for the Heading role (level clamped 1–9, default 2).
    Also missing upstream.
  - Both go upstream as pull requests. The vendored copies leave once upstream releases
    include them.
- Desktop workspace audit (`apps/desktop` is its own workspace, as `apps/ui` is):
  - `cargo audit`: no vulnerabilities, 8 unmaintained warnings: chrono RUSTSEC-2026-0543,
    instant, paste, rustls-pemfile, ttf-parser, zbus_names, zvariant, zvariant_derive.
  - `cargo deny check` passes with `apps/desktop/deny.toml`. That is the root policy plus
    per-crate licence exceptions:
    - permissive: arrayref (BSD-2-Clause), enum-iterator and enum-iterator-derive (0BSD),
      notify and tiny-keccak (CC0-1.0), slotmap (Zlib);
    - MPL-2.0, file-level copyleft, used unmodified: cbindgen (build time only), dwrote
      (Windows fonts) and option-ext. Their notices go on the licences page in M5.
  - No OpenSSL in the tree.
- Decision:
  - **GPUI stays** for macOS, Windows and Linux, with the vendored AccessKit fixes.
  - `apps/desktop` pins **Rust 1.100.0**: gpui-pre's macros use `str::trim_prefix`. The rest
    of the repository stays on 1.99.1 until it is bumped deliberately.
- Consequences:
  - Not verified, and why:
    - Orca's speech: the VM's screen was locked, so key-driven speech couldn't run.
    - NVDA's and Narrator's speech: NVDA isn't installed in the VM. The UIA check reads what
      they read.
    - NVDA was not installed: the Windows VM keeps filling its disk limit while idle, and the
      owner chose to test only on the Mac for now.
  - M5 must run all three checks (`a11y_gate`, `atspi_check.py`, `uia_check`) on every screen
    it adds, plus the VoiceOver run. A list where choosing an item opens it is a
    single-choice `ListBox`; `List`/`ListItem` are for lists nothing is chosen in, like the
    messages.
  - The phone shells use `chat.songbird.phx` while the NSH app (`chat.songbird.app`) is the
    reference. M6 switches them.

## D-0191 — BoltFFI, not UniFFI, between the core and SwiftUI and Compose, by benchmark

- Date: 2026-12-05
- Status: accepted
- Decided by: benchmark on the owner's iPhone (agent), under D-0190's gate
- Context:
  - `trials/ffi-bench` binds one shared implementation of the core's API shapes with BoltFFI
    0.32.1 and with UniFFI 0.33.0, so the binding is the only difference measured.
  - The SwiftUI bench app ran on an iPhone 18 Pro Max (iPhone19,7) on iOS 27.2.1, through
    VMPal.
  - Release profile as shipped: `lto = "fat"`, `codegen-units = 1`, stripped. Each figure is
    the median of 7 runs. Each binding ran twice:
    `docs/reports/PHX-M0/iphone18-{boltffi,uniffi}.log`.
- Measured (run 1 / run 2):

  | Shape | BoltFFI | UniFFI |
  | --- | --- | --- |
  | no-op call | 1.42 / 1.47 ns | 5.85 / 3.72 ns |
  | 64-byte string echo | 170.8 / 173.1 ns | 78.4 / 77.9 ns |
  | chat list, 1,000 records | 122.4 / 123.3 µs | 862 / 870 µs |
  | async call on the core's runtime | 10.8 / 9.53 µs | 4.97 / 5.35 µs |
  | state stream, 100k states | 1.238M / 1.279M per s | 566k / 574k per s |
  | platform callback | 6.45 / 7.14 ns | 31.4 / 30.9 ns |
  | vault-key callback, 32 bytes | 112 / 109 ns | 141.5 / 143.5 ns |
  | video frame out, 1280×720 RGBA | 11,720 / 11,569 MB/s | 2,194 / 2,203 MB/s |
  | video frame in, 1280×720 RGBA | 29,755 / 29,365 MB/s | 1,342 / 1,344 MB/s |
  | executable | 1,066,240 B | 1,142,432 B (BoltFFI −6.7%) |

  - BoltFFI wins the shapes that dominate a messenger: lists (7×), streams (2.2×), callbacks
    (5×) and frames (5–22×).
  - It loses two:
    - string arguments: they are wire-encoded, 2.2× slower, about 95 ns per 64 bytes;
    - async calls: about 2× slower, around 5 µs more.
  - Neither matters at UI rates: one keystroke, one call per screen.
- Licences, audits, supply chain:
  - BoltFFI is MIT. UniFFI is MPL-2.0.
  - BoltFFI has no audit in our cargo-vet imports. `supply-chain/config.toml` exempts boltffi,
    boltffi_ast, boltffi_binding, boltffi_core, boltffi_macros and boltffi_scan 0.32.1
    (safe-to-deploy), with notes. `cargo vet` passes (166 fully audited, 27 partially, 400
    exempted).
  - `cargo deny`: bans, licences and sources pass with BoltFFI. Advisories fail only on what
    the branch base already has: curve25519-dalek 4.1.3 and 5.0.0 (RUSTSEC-2026-0620, fixed
    in ≥5.1.0) and the yanked pin-project-lite 0.2.17. `cargo audit` reports the same two.
- Decision:
  - **BoltFFI 0.32.1**, pinned exactly (`boltffi = "=0.32.1"`), in `crates/songbird-ffi`
    over `crates/session`.
  - Bindings are generated at build time by `scripts/build-core.sh` and never committed.
  - `songbird-ffi` is the one crate that allows `unsafe_code` (`deny`, not `forbid`), only for
    the `extern "C"` that BoltFFI's macros expand to. It has no hand-written unsafe code.
- Consequences (M1 must know):
  - `EventSubscription` (the `#[ffi_stream]` behind `states()`) is single-producer,
    single-consumer:
    - `push_event` refuses when the buffer (64) is full, and the feeder retries every 5 ms;
    - `unsubscribe` drops unread events.
    The core keeps state in `Observable`s, so a reader catches up from `state()`.
  - One core per process (`RUNNING`). A second `start` gets `AlreadyRunning`.
  - Hot paths take `Vec<u8>` or records, not many small strings. Async calls go to the core's
    own runtime only where waiting is real.
  - The generated Swift doesn't pass Swift 6 strict concurrency (a global mutable vtable), so
    it compiles as a Swift 5 static framework (`SongbirdCore`) under the Swift 6 app. Report
    this upstream.
  - Android: the generated Kotlin goes in `kotlin.directories` (AGP 9 built-in Kotlin) and
    needs kotlinx-coroutines.
  - Android benchmark: VMPal has no Android device, so the numbers are iPhone-only. The
    BoltFFI core ran on the Android 16 emulator: `docs/reports/PHX-M0/android-emulator-core.png`.

## D-0190 — Leaving NSH: native phone apps and a GPUI desktop on one Rust core

- Date: 2026-12-05
- Status: accepted; `PHX-plan.md` approved by the owner on 2026-12-05 ("aprove all", every
  recommendation), with three conditions: "keep the same color scheme", "keep the same icon",
  and "dont miss any feature we implemented to this day" (`PHX-features.md` is the parity
  checklist)
- Decided by: owner ("phoenix path it is. i am sick of mixing native code with nsh and missing
  things from nsh and their immature ecosystem")
- Context:
  - D-0189's phone tests found that a call can't be answered on a locked iPhone. NSH starts
    its engine only with a window, and the app's logic runs on that engine
    (`LOCK-plan.md`).
  - The owner first approved an engine-free core under NSH (`LOCK-plan.md`, "Approve all"),
    then weighed leaving NSH: 35 wrapper sites in `backend/`, the native code written around
    NSH's gaps, and its young ecosystem.
- Options considered:
  - Stay on NSH with an engine-free core: the fastest, with the screens kept.
  - Native phone UIs with Compose Multiplatform on desktop: two UI codebases.
  - Native phone UIs with a GPUI desktop, Discord's Phoenix path: three UI codebases, a Rust
    desktop.
  - Flutter: a full rewrite, and the same windowless-engine problem on iOS.
- Decision:
  1. **The Phoenix path.** iOS in SwiftUI and Android in Jetpack Compose, both over the Rust
     core through BoltFFI. macOS, Windows and Linux in GPUI, calling the core directly.
  2. **One engine-free Rust core** (`crates/session`) owns the runtime, the store, the one
     `Messenger`, the HTTP client (rustls on aws-lc-rs), delivery and the call controller,
     and starts at launch with or without a screen.
  3. **Carried over from the approved `LOCK-plan.md`:** caller names on the lock screen with a
     setting to hide them; answering while the app is locked, with the app staying locked;
     Android answering from a `CallStyle` notification, with no app screen over the lock.
  4. **Two gates in M0:** BoltFFI is chosen by benchmark against UniFFI on the core's real API
     shapes, and GPUI must work with screen readers (VoiceOver, NVDA, Orca) before desktop
     screens are built.
- Consequences:
  - `apps/ui` (NSH) is retired once the native apps reach parity (M6).
  - The phones' platform code moves from Rust (objc2, JNI) to Swift and Kotlin.
  - Three UI codebases replace one, and the shared logic moves into the core to keep them
    thin.
  - Prompt 8's deferred push host work (CallKit, PushKit, the Gradle host, the APNs and FCM
    steps) becomes part of the native apps' milestones.
  - Revisit GPUI if its accessibility gate fails (`PHX-plan.md` question 3).

## D-0189 — What two iPhones found: calls, screen sharing, profiles, the router's keepalive

- Date: 2026-12-04
- Status: accepted
- Decided by: agent, on the owner's request ("continue testing the rest of the checklist")
- Context: `docs/VERIFY.md` §1 run on two physical iPhones (an iPhone 18 Pro Max and an iPhone 16
  Pro Max) against the LAN test server. Each failure found was fixed in the app, never in NSH
  and never by changing the protocol.
- Evidence: the phones' screens and console logs. The test relay now uses socat instead of
  busybox `nc`. `nc` didn't pass on the server's close of an idle connection (the API closes
  them after 10 s), so a reused pooled connection hung until its 20 s deadline: the
  "server didn't answer in time" and stuck "Connecting…" failures came from the tooling, not
  the app. A Python keep-alive check confirmed closes now pass through. `cargo test --lib calls`
  in `apps/ui` passes (14 tests). The new `valkey_live` test
  (`a_subscribed_connection_survives_its_keepalive`) wasn't run in this pass; it runs in CI
  against Valkey.
- Decision:
  1. **The router's keepalive accepts any reply.** Valkey answers PING on a subscribed connection
     with `["pong", ""]`, which `ping::<String>()` refused, so every healthy connection was
     taken for dead each ping interval, reconnected, and every session drained its mailbox.
  2. **PushKit and CallKit start at launch** (D-0176), from the native module's
     `ApplicationEvent::Launched`. iOS launches the app for a VoIP push with no window, and the
     engine starts only with a window. The system's call events wait until the engine takes
     them (`callkit::install`). A call the system shows but the app never claims ends after the
     offer's lifetime (60 s).
  3. **The app's logger is installed in the native module**, before NSH installs its own;
     installed later it lost on every phone and the support log stayed empty. Lines also go to
     the unified log. app-core logs fixed reasons for silent drops (`dropped!`): never an
     account, device, group, key or content (invariant 6).
  4. **Profiles reach contacts.** A digest of what the server holds is checked at every
     connection, and an upload that was lost goes again. Uploads run one at a time, and a
     refused version is read and retried once. Contacts are told about a change by a sealed,
     silent `profile_changed`. Group messages carry the sender's profile key (PROTOCOL §5.10),
     except while the group holds a blocked account or a device not yet named. Group members
     are named from the group itself, not the creator's list.
  5. **Group calls:**
     - **Hello replies:** the first time a participant's hello verifies, the reply is sent
       again, even if one went before. One sent before the peer had the key was dropped, and
       the peer stayed "Joining…".
     - **Ring cancelled:** a caller who leaves before anyone joins cancels the ring with a
       hangup sent as a group MLS body. Before, it rang on for 120 s.
     - **Audio-only controls:** a group audio call's ticket grants the microphone only
       (PROTOCOL §8.1, the 128-person audio cap). The call screen hides the camera, the switch
       to video and screen sharing instead of offering what can't be published.
  6. **The camera failing to publish turns the camera off again** and says so ("Your camera
     couldn't be shared."). Before, the preview showed a picture nobody received.
  7. **Phone screen sharing** (D-0180):
     - **Entry:** phones get a "Share screen" / "Stop sharing" row in More.
     - **Picker:** the hidden broadcast picker's button is found at any depth and pressed;
       recent iOS nests it below a direct subview.
     - **Sharing state:** "sharing" shows only once capture has started.
     - **Task ownership:** share and camera tasks run detached (`call_task`). NSH's `spawn`
       ends with its owner, and a press in the More sheet runs under the sheet. When the sheet
       closed, the share's task was cancelled, so the app never learned the share had started
       or ended, while frames kept flowing.
     - **Frame size:** frames are fitted within the published size, so a phone's whole screen
       or a 1080p camera isn't encoded at the declared size's bitrate.
  8. The support log page wraps its lines; sideways scrolling inside the page cut them off.
- Consequences:
  - **Locked-phone answer:** answering from the lock screen on iOS is still open. With no
    window the engine never starts, so CallKit's answer can't join the call. This needs native
    code that runs the call without the engine; see `VERIFY.md`.
  - **Remote video tile:** when a participant's screen share or camera track ends, the other
    side keeps a black tile. `songbird-calls-media` has no event for an unsubscribed track,
    and the frame loop holds the track. The fix is planned: a `VideoGone` event and a stop
    handle per track.
  - **Foreground ring:** a phone in the foreground shows the CallKit banner, an in-app
    notification and the ring screen at once.
  - The `PREVIEW_BUILD` diagnostics added for calls stay in preview builds only.

## D-0188 — NSH 0.7 throughout, and what it replaces

- Date: 2026-11-25
- Status: accepted by the agent on the owner's request ("use NSH 0.7 at full power, and cut the
  Swift/Kotlin host code it now covers")
- Decided by: agent
- Context: NSH 0.7.0 shipped on 2026-11-25 (606 pull requests since 0.6). The app, the camera
  crate and the dev-dependencies were on 0.6.0. Several app workarounds cite NSH limits, and
  the iOS and Android hosts carried code of Songbird's own around NSH.
- Evidence read: the v0.7.0 release notes; the 0.6.0 and 0.7.0 sources of `nsh-core`,
  `nsh-base`, `nsh-platform-{ios,apple,macos,android}`; `nsh-extra` 0.7.0; nsh.dev's nshm,
  packaging, Android and native-component pages.
- Options considered: for each 0.7 feature, adopt it or keep the app's own code. For the new
  `nsh-*` crates on crates.io, the release's own (`nsh-extra`, longbridge/nsh, Apache-2.0) versus
  the third-party SuperNSH ones (`nsh-http`, `nsh-secure-storage`, `nsh-biometrics`,
  `nsh-background`, `nsh-share`, `nsh-permissions`, `nsh-firebase-*`: one author, first
  published the day before, not part of the release): refused, Songbird's own audited code
  stays. For Android: NSH packaging alone (it takes prebuilt jar/AAR/dex and a few manifest
  elements, but compiles no Java, resolves no Maven libraries and declares no
  `<activity-alias>`) versus keeping the Gradle host for those and dropping only Songbird's own
  activity (chosen).
- Decision:
  1. **NSH 0.7.0 everywhere**: `nsh-core`, `nsh-base`, the platform crates, `nsh-engine` and
     `nsh-testing` in `apps/ui`; the platform crates in `apps/camera`. Building needs the 0.7
     `nsh` command. A stale `apps/ui/.nsh` from another `nsh` version breaks the generated
     workspace (`no matching package named …-hack`): delete it.
  2. **Nothing the server sends is cached by the system** (`HttpRequest::cache(NoStore)`, new in
     0.7, on every request in `backend::transfer`): NSH's Apple stack used the shared
     `URLCache`, a database on disk outside the encrypted store, which could keep API answers,
     key bundles and sealed files.
  3. **Auto-download follows the link in use** (`network()`, new in 0.7): the mobile-data choice
     on cellular, on a costly link (a hotspot, a metered network) or in Low Data Mode / Data
     Saver, the Wi-Fi choice on Wi-Fi and wired links; where the platform can't tell (Windows,
     Linux), the old rule (phones mobile, desktops Wi-Fi). **Delivery reconnects when the route
     changes** (back online, or Wi-Fi handing over to cellular) instead of waiting out the dead
     socket's idle limit; the outboxes make a reconnect safe (D-0186, D-0187).
  4. **Copying says what happened**: clipboard writes now answer whether the system took them
     (0.7); `ui::copy` toasts "Couldn't copy" when it refused (macOS, Windows) and the usual
     message otherwise (iOS, Android and Linux can't tell).
  5. **`nsh-extra` 0.7** (the release's official modules; `nsh add nsh-extra --features
     push,location`, so it is in `nsh.json` `dependencies` and `nsh.lock`):
     - `push` on iOS: the APNs token from NSH's own app delegate
       (`nsh_platform_ios::on_application_event`, new in 0.7). It replaces the device crate's
       `class_addMethod` on NSH's delegate class (two `unsafe` C callbacks). The Notification
       Service Extension's wake-up (thread `songbird`) neither shows nor sounds while the app is
       in front: the open app has the message already and its own notifier decides. Android
       stays on UnifiedPush through the device crate (`nsh-extra` push wants one token string;
       a Web Push endpoint is a URL and two keys).
     - `location` on macOS and iOS: CoreLocation at about 100 m, asked once (the person's
       answer first, without a deadline), then 30 s for the fix. It replaces the device crate's
       `CLLocationManager` delegate and its `objc2-core-location` dependency. Android, Windows
       and Linux keep the device crate's. The app's own usage descriptions win over the
       module's defaults in the packaged `Info.plist` (checked).
     - Not used: `camera` (one still from the system's camera; Songbird's camera does the live
       preview, code scanning, video and call video), `photos` (reads the library; Songbird
       only saves to it), `speech`.
  6. **Android: NSH's own activity.** 0.7's `AppActivity` keeps the running app across activity
     recreation, receives shares and owns the system bars, and an app's crate can make Android
     components (`#[native_components(android)]`). Songbird's `SongbirdActivity` and the
     `com.longbridge.nsh.SongbirdHost` shim (NSH's package-private helpers reached from inside
     its package) are gone: the camera preview and call video are Rust components in the camera
     crate (`android::register`) over the same Java views; a start-up provider
     (`chat.songbird.app.Startup`, as NSH's docs say for start-up work, since an NSH app has no
     `Application` of its own) hands the activity in front to the camera and device bridges; a
     headless fragment (`Results`) takes their permission answers and the screen capture's
     result. The Gradle host stays for what NSH packaging can't hold: CameraX, UnifiedPush and
     Play Billing from Maven, Songbird's services, and the icon aliases (D-0179).
  7. **Screen readers hear running actions** (`Button` `busy`, new in 0.7) on Register this
     device, Message this username, the photo sheet's send and the onboarding profile's save.
  8. **The desktop app declares its window** (0.7's window model: the root's `main_window()`
     is a hidden host whose `show`, `hide`, `focus` and `close` do nothing). Everything shows in
     `desktop::app_window` (`window().id("main")`, 1200 × 832 at first, where the user left it
     after that); on phones a window is the app's one surface. The tray's close-to-tray, "show
     Songbird", the notifier's focus and the demo's hide act on that window, and the Dock's
     reopen brings it back, closed or hidden. Without this, the tray, the notifier and the
     close-to-tray rule would act on the hidden host, so nothing would come back from the tray.
- Not changed, checked in the 0.7 sources:
  - **Blurred stand-ins stay PNGs** (D-0186): `ImageData::from_rgba` still hands platforms a
    stored PNG, only macOS draws the pixel buffer itself, and iOS's image loading is unchanged.
  - **Photo and link tiles keep `view()` with `on_press`/`on_long_press`**: `nsh_base::button`
    still has no long press, and iOS's press recognizer is unchanged but for haptics.
  - **No upload or download percentages** (D-0186): the Rust `fetch` still answers with the whole
    response; streamed bodies exist only between the engine and the platform, for JS.
  - **API calls keep their own deadline** (`within`, `deadline_of`): 0.7's request has a cache
    mode and no timeout. Dropping the waiting task still cancels the request.
- Consequences: 0.7's breaking changes that touch Songbird: desktop windows close independently
  under quit modes (the default: macOS keeps running with no window, Windows and Linux quit,
  which is what closing with the tray icon hidden did before; with the icon, closing hides); on
  Apple, presses of notifications NSH didn't show go to a native handler
  (`nsh-extra` push installs one; the extension's wake-up opens no chat anyway); clipboard
  writes answer. Phone builds need the 0.7 `nsh` (kept apart from the 0.6 one other branches use
  until they move).
- Evidence: `apps/ui` `cargo test` 247 pass (two new: the link picks the auto-download choice;
  a new route reconnects); `cargo check --all-targets` without warnings; clippy without findings
  on the changed lines of `apps/ui` (macOS and iOS), `apps/device` (macOS and iOS) and
  `apps/camera` (Android). The iOS device build (`nsh package --target ios`, nsh 0.7) builds and
  signs, and installs on the iPhone 18; its `Info.plist` keeps Songbird's usage descriptions and
  background modes. The Android APK builds (Gradle lint passes) and, on the arm64 emulator
  (Android 16), runs in NSH's `AppActivity` and keeps its page and process through a
  configuration change. The macOS app (development host and the packaged app) opens its
  "Songbird" window at 1200 × 832; the Mac's screen was locked, so what it draws wasn't seen.
  Not checked on a device: the screens on the iPhones (both locked, their
  screen runner unreachable), the APNs token and the location prompt on iOS, the camera preview,
  permission prompts and screen capture on Android (every camera screen needs an account, and
  the emulator build can't reach the LAN server over plain HTTP).
- Found in passing, not changed here: on Android, the system Back on onboarding's "Scan this code
  with your phone" leaves the app instead of going back a page; the 0.6 build does the same.

## D-0187 — Uploads and downloads without holding app-core; a group outbox

- Date: 2026-11-24
- Status: accepted by the agent on the owner's request (the next alpha step after D-0186)
- Decided by: agent
- Context: the app holds app-core behind one lock. A photo's upload ran inside it, so on a slow
  link everything else waited for the upload: messages arriving, receipts, other sends,
  downloads. Downloads held it the same way. Group messages had no outbox: one that met a
  network failure was deleted and sent again as a new message, so if the server had taken it
  (its answer lost) members saw it twice. Two more faults turned up: a message deleted while
  it waited to upload was still sent at the next flush, and a group message's tick never moved
  on screen (the app looked for it only in 1:1 chats).
- Options considered: a lock per chat in the app (a large change to every call into
  app-core, and uploads would still block their own chat) versus app-core doing its network
  work in steps a host runs between short locked calls (chosen: the network part needs only
  `Net`, which the app can make anywhere). For groups: resend the stored MLS message always
  (a member who joined later can't read it) versus seal again every time (a lost answer would
  reach members twice) versus resend as sealed while the epoch holds and seal again once it has
  moved (chosen).
- Decision:
  1. **Uploads in steps** (`Messenger::prepare_files_in`, `prepare_group_files_in`,
     `next_upload`, `UploadJob::upload`, `uploaded`, `finish_media`): stored first with no
     network (D-0186), then each file is encrypted under the lock, uploaded without it, and
     recorded under it; the send is the last short step. The app runs them in
     `finish_unlocked`, one upload of a message at a time (a flush never starts a second), so
     the photos of an album upload side by side. `send_files` and `flush_outbox` still do
     everything in one call for hosts that don't need this.
  2. **Downloads in steps** (`file_here`, `attachments::download`, `keep_file`), the same way.
  3. **A group outbox** (store schema 10, `group_outbox`): the sealed MLS message, its epoch,
     idempotency key and franking commitment, kept until the server answers. With no
     connection the message waits as Sending and goes on the next flush with the same id;
     while the group is in the same epoch it goes as sealed with the same key, so a message
     the server took is kept once; once the epoch has moved it is sealed again for the current
     epoch (same message id: members who had it drop the repeat by its id). Refused for good,
     or the group left, it is Failed. Every group send goes through it (texts, replies,
     reactions, edits, polls, photos).
  4. **Deleting a waiting message ends its wait** (1:1 outbox, group outbox, photo uploads).
  5. **Ticks in groups**: the app finds a group's messages when their status changes.
  6. **Reads sent as POSTs go once more** on a dead connection, signed afresh (D-0186's rule
     for GETs): device lists, identity keys, key and key-package fetches, a group's delivery
     key, state and change log, community state, key transparency. Found on an iPhone:
     creating a group failed when its delivery-key fetch hung. A key fetch tried twice uses
     up one more key, which is refilled. Writes are never repeated.
  7. **Development builds name a failing call** (its method and path without ids, and the
     status or the problem) and why a group wasn't created or waiting messages didn't go.
- Consequences: a view-once photo still uploads under the lock (one file, sent rarely). The
  core is still one lock: a slow device-list fetch or send (bounded: 20 s and 15 s, D-0186)
  still holds it while it runs.
- Evidence: `tests/e2e`: `a_photo_uploads_while_the_core_does_other_work` (a message arrives
  between steps; the receiver downloads in steps), `a_group_message_sent_offline_goes_later_once_with_its_id`
  (the group moves to a new epoch while it waits; Carol, who joined in it, reads the message),
  `a_group_message_whose_answer_was_lost_is_not_doubled`,
  `a_message_deleted_while_waiting_is_never_sent`; all 30 A2 tests pass. On the iPhones (the
  sender's side; the receiver's screen wasn't reachable by the test tools, its receipts were):
  with new API connections held 20 s, two photos spun while a text sent after them was
  delivered within 3 s; an album sent with the server unreachable went by itself, delivered,
  once it was back; photos whose uploads ran out of time went once the link was normal. Groups
  couldn't be tried on the phones: the LAN test server runs without the API's send stack
  (Iggy), which group creation needs; the end-to-end tests run the real one.

## D-0186 — Photos sent together: albums that hold their shape, blurred stand-ins, loading spinners

- Date: 2026-11-24
- Status: accepted by the agent on the owner's request ("like WhatsApp": photos sent together
  loaded "very weird" on the other phone), tested on two iPhones
- Decided by: agent
- Context: the app grouped photos into an album by time alone (four or more in a row from one
  sender, a minute apart), drawn with zero-height hidden rows in the virtualized list. On two
  iPhones the receiver saw single photos that folded into an album at the fourth, the list
  jumping and briefly painting recycled cells, empty grey frames that popped into photos, and no
  sign anything was loading. The first of five photos to a new contact was also lost for good:
  app-core dropped a session-opening message whose sender's device list couldn't be fetched just
  then (fixed here too).
- Options considered: one message with many attachments (Signal: atomic, but no reply, reaction
  or delete per photo, unlike WhatsApp) versus one message per photo carrying the album (chosen:
  WhatsApp's behaviour, every photo still a message of its own). Byte-level upload and download
  progress versus an honest spinner (chosen: NSH's HTTP client reports no progress, and NSH is not
  changed for the app; a request to NSH). A small JPEG thumbnail in the pointer versus BlurHash
  (chosen: the schema already had `blurhash`, a few dozen characters, no picture of the photo
  leaves the device before the photo itself).
- Decision:
  1. **Protocol**: `Message.album` (`Album`: a 16-byte random id, `index`, `count` 2–100), valid
     only with attachments and not view-once (PROTOCOL §5.4). Backward compatible: older apps
     ignore it.
  2. **The list has one row per album** (`logic::rows`), at the album's first item in the chat;
     items join it in album order whatever order they arrive in, so nothing above or below moves.
     Fewer than four stay single photos (as WhatsApp). An incoming album keeps a spinning place for
     items still on their way for 5 minutes after its newest item; a deleted item leaves the album
     without a place to wait for. Untagged photos from older apps keep the time rule.
  3. **BlurHash** (`app-core::blurhash`, pure arithmetic, sampled at pixel centres so flat areas
     come back flat; malformed hashes are refused): the sender computes it off the main thread
     from a JPEG (`zune-jpeg`, already in the app through NSH) or a PNG (screenshots; `png`,
     already in the lockfile, every colour type, transparency drawn on dark, at most 64 MiB of
     pixels decoded), told apart by their bytes; the receiver draws it at once, as a 24 × 24 PNG
     (a raw pixel source drew nothing on iOS). A tile mounts no image until it has a source.
  4. **Spinners** (`ui::media_spinner`): over a photo uploading (the user's), downloading, or a
     place still on its way; the album's status line is its worst photo's, and Retry resends
     every failed photo of it. Download and retry buttons (`ui::media_btn`) sit on the same
     dark disc, so they read on a light photo. Under an album's "+N" only the picture shows.
     The viewer follows its photo (stand-in, spinner, retry, then the photo as it arrives; it
     read the source once, so a photo opened before it had downloaded stayed black). Downloads
     that failed try again by themselves on every reconnect, as sends do.
  5. **Lost first messages**: app-core returns an error (not "nothing") when a message can't be
     decrypted because the sender's device list couldn't be fetched for a passing reason
     (network, 408, 429, 5xx); the app leaves it on the server and reconnects once after 20 s so
     it comes again. Development builds print the kind of a failure to store (no content).
  6. **Photos are written before any network** (app-core, schema 9: `pending_media`): the
     message (its id fixed), its content with pointers still to upload, and this device's copy
     of each file, all in the encrypted store; then uploads (each kept as done) and the send, 1:1
     through the outbox with its idempotency key, to a group sealed for the current epoch. With
     no connection it waits as Sending, survives a restart, and goes on the next flush (on every
     reconnect and every 15 s) with the same id, so a retry never makes a second message.
     Retry of a photo that failed for another reason reads its bytes back from the store.
  7. **A send waits 15 s for the server's answer**, then the connection is made again (a
     connection that died silently held sends for the client's 90 s idle limit); nothing
     unconfirmed is lost or doubled (6). **An API call waits 20 s** (and its body's time at
     32 KiB/s), not the system's 60 s idle limit (a username lookup on a dead connection spun
     for a minute); a read that runs out goes once more on a fresh connection, a signed one
     signed afresh (the server takes each signature once), and the username lookup counts as a
     read. Uploads and downloads keep the system's idle limit, which resets whenever data moves:
     a big file on a slow link takes long on purpose.
  8. **Where and when a photo was taken stays on the device** (`app-core::metadata`): JPEG
     EXIF, XMP, comments and other APPn segments, and PNG text, time and EXIF chunks, are
     removed before a photo is stored or sent; the colour profile and Adobe's transform stay,
     and the orientation is kept as a one-entry EXIF so photos stand the right way. Anything
     not understood is sent unchanged (the parser never guesses).
  9. **Holding a photo, a video or a link preview opens the message menu** (their own tap
     targets ended a hold as a tap, opening the viewer or the link).
  10. **A message request is named by its profile name** (the username of a stranger never
      reaches the device; the card said only "@"), and "Message this username" says it is
      finding them, with a spinner, and takes no second tap meanwhile. No screen shows a bare
      "@": one helper (`ui::handle`) gives "@name" or nothing, for contacts known only by key
      and for this account when its claim failed at sign-up, and an empty row subtitle draws no
      line.
- Consequences: true progress percentages wait on NSH. Photos picked at once go out in pick
  order; a long album shows its spinners until each upload finishes. Group text messages still
  have no outbox (a failed one is retried as a new message). RUSTSEC-2026-0592 (a stack
  overflow in `url`'s `origin()` on nested `blob:` URLs), published while this was checked,
  is fixed by `url` 2.5.9; its `cargo vet` exemption moves from 2.5.8 to 2.5.9, and
  `form_urlencoded` 1.2.3 (6 lines changed, released with it) is exempted until the imported
  audits cover both.
- Evidence: `tests/e2e`: `a_photo_sent_offline_goes_later_with_its_own_id_once`,
  `photos_sent_together_to_a_new_contact_all_arrive`,
  `a_first_message_survives_a_failed_device_list_fetch` (fails without the fix),
  `an_album_arrives_with_its_places_and_stand_ins`; `logic` row tests (order, waiting, small
  albums, a message in between, deletion, senders, duplicates, the time rule); `blurhash` and
  `metadata` tests with property tests (GPS, XMP and comments gone; orientation and colour
  profile kept; malformed files unchanged); content validation tests; request naming tests;
  stand-ins for every PNG colour type and depth; the API deadline. On two iPhones: albums whole
  from the first item, chats opening at their end, four photos sent while the relay was down
  going out by themselves when it came back; with the API cut and delivery up, every photo of
  two albums (screenshots too) arriving as its blurred stand-in with a retry button, in the
  chat and in the viewer, and becoming the photo on retry once the API was back; an upload
  on a dead connection failing after the system's idle limit and going again by itself; a
  username lookup on a dead connection answering in time; holding a single photo opening its
  menu.

## D-0185 — PR #72's checks: reviewed CodeQL lines, Semgrep markers, the SQLite advisory

- Date: 2026-11-22
- Status: accepted (the owner approved the three waivers, 2026-11-22)
- Decided by: owner, on the agent's review
- Context: PR #72 (A2) failed three checks. The quality bar stopped at `cargo fmt`; run locally
  past it, the client-crypto manifest guard and `cargo deny` failed too. CodeQL (Rust,
  `security-extended`) reported 20 `rust/hard-coded-cryptographic-value` findings outside
  `tests/`; Semgrep reported 123 blocking findings in the new native code.
- Decision:
  1. **Fixed in code, not waived.** `cargo fmt`. CodeQL: buffers zero-filled then overwritten
     (`unhex`, `pow::decode`, the ratchet's nonce split) now come from `try_into`; unit tests in
     `src/` use random keys and nonces. Semgrep: app-core's store test uses `tempfile` (already
     the workspace's test dependency). The manifest guard (`crates/groups/tests/
     no_service_links_client_crypto.rs`) exempts the client core `crates/app-core` by name, which
     keeps OpenMLS state on the device (D-0145), and now fails if any service or other crate
     depends on it.
  2. **CodeQL, 11 reviewed lines waived** in `.github/codeql-waivers.json`, read by
     `scripts/codeql-gate.py` (which also keeps D-0015's `tests/` waiver). A waiver matches the
     rule, the file and the exact trimmed source line, so an edited or new line fails again;
     unused waivers are reported. The lines: PQXDH's and the Double Ratchet's zero HKDF salts
     and HPKE's empty salts (required by their specifications); public domain labels used as
     HKDF salts or blob contexts; the envelope's fixed nonce, under a key derived from a fresh
     ephemeral X25519 exchange that seals exactly one message.
  3. **Semgrep, as D-0118:** each of the 119 `unsafe` lines in `apps/camera`, `apps/device` and
     `crates/aws-lc-ext` (recorded exceptions D-0110, D-0172 to D-0174, D-0145) checked for its
     `SAFETY:` comment and marked `// nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage`;
     the passkey probe's argument (`args`) and the iOS photo save's sandboxed temporary file
     (`temp-dir`) marked with their reasons. No rule changed or disabled.
  4. **RUSTSEC-2026-0459 ignored** in `deny.toml` (and `.cargo/audit.toml`'s reason corrected:
     the crate is now built). SQLite before 3.54 can return stale memory for a crafted database
     and `-wal` pair. Exposure needs a less trusted party to write both files; app-core opens
     only its own sandboxed database and the maps tool only tiles our pipeline made. The fix
     (rusqlite 0.41+, SQLCipher 4.20 with SQLite 3.54.1) does not resolve: OpenMLS 0.9.2, the
     latest, pins its optional SQLite storage to rusqlite 0.37 and `links = "sqlite3"` allows one
     copy.
  5. **cargo-vet:** `flate2`, `miniz_oxide`, `crc32fast`, `adler2` and `simd-adler32` exempt
     with notes: they reach only the operator-run maps import tool (D-0142, gzip of tiles).
- Consequences: the iOS photo save could hand Photos the bytes instead of a file (no plaintext
  copy on disk); not done until videos are checked on a device. Revisit the SQLite ignore with
  the next OpenMLS release, by 2027-02-22.
- Evidence (2026-11-22, local): Semgrep 1.185.0 with CI's configs, 0 findings; `cargo deny
  check`, `cargo vet --locked` ok; `scripts/codeql-gate.py` on the PR's SARIF waives the 11 lines and fails only on
  the 9 rewritten ones; `cargo xtask workflows` ok.

## D-0184 — No mock a real account can reach

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Context: the real-device pass (D-0183) found demo behaviour reachable by real accounts: a
  WhatsApp link that "linked" nothing, support requests that sent nothing, made-up receipt
  times, message requests never shown. An audit of every `mock` path in `apps/ui` (and every
  store intent, for real chats and accounts) followed.
- Rule: **only the demo fixtures (`store::demo()`) simulate**. A real account's intent reaches
  app-core or the server, or, where the service doesn't exist yet, the entry point says so
  plainly. Nothing says "sent", "linked" or "reported" before the server has answered.
- Decision:
  - **The server switch**: "Connect to Songbird's server" showed for real accounts and, off,
    sent every screen down its sample-data branch. It shows only for the demo fixtures, and
    `set_enabled(false)` is refused otherwise. The demo camera (a scanner that "sees" a code)
    and the demo arrivals (`SONGBIRD_DEMO_ARRIVALS`) are the demo fixtures' only, not every
    preview build's.
  - **Message requests** (PROTOCOL §5.10): app-core's store (schema 8) marks each account the
    user *accepted*: wrote to (every 1:1 send), accepted the request of, or whose chat another
    of the user's devices wrote to (sent transcripts). Accounts known before schema 8 count as
    accepted. A 1:1 chat with anyone else is a request (`Messenger::is_request`), shown under
    Message requests; it gets no read receipts until accepted. Accept, delete and block are
    real (`accept_request`, `delete_request`, the block), and accept and delete reach the
    user's other devices as `SyncMessage.request_response`. Report-and-block reports, blocks,
    then deletes, in that order in one task (the report needs the messages).
  - **Deleting**: chats, cleared chats and "delete for me" were removed from the screen only,
    and came back at the next start. app-core deletes them (`delete_chat`, `clear_chat`,
    `delete_message` with their files, reactions, receipts, report proofs, pins and polls; the
    list's preview never keeps a deleted message's text).
  - **Sending**: an edit from the composer never reached the network (it called the local
    edit); it is sent as a revision now, within a 15-minute window the UI enforces. "Retry" on a
    failed real message faked Sent, Delivered and Read and then a canned reply from the real
    contact; it deletes app-core's failed copy and sends again. A chat no server carries fails
    its messages instead of simulating them. Files dropped on a desktop chat and photos from
    the in-chat camera are sent as encrypted attachments (they were bodies with no bytes).
  - **Reports**: every Report said "Reported. Thank you." at once; the result is said when the
    server answers. Groups and channels are reportable for real: app-core keeps each group
    message's franking proof too, and `report_group` reports the newest five from others,
    each against its own sender (the server accepts a group's shared body, §5.14).
  - **Group admin** (§6.6, §6.8): roles ("make admin"), permissions (who sends, adds, edits the
    info, calls; approval), and the group's name and description changed this device only.
    Roles and policy are commits of the roles extension, which every member checks
    (`roles::authorize`); name and description are `GroupUpdate`s each receiver accepts only
    from those the roles let edit the info (a description no longer overwrites the title).
    Pinning and deleting others' messages are the protocol's (moderators and above), so for a
    real group those two switches show as fixed. A link's expiry and number of joins are
    registered with the server (`ttl`, `max_uses`, already in §6.8), so changing them makes a
    new link; the screen says "Up to 10 people can join with it", not a count of joins the
    server doesn't share. Unfollowing a channel leaves it. A real account's group of one (the
    first run's "Create a group") is a real group, its link made on the server.
  - **Message info**: delivered and read times were the send time plus one and two minutes.
    app-core keeps each level's own time per recipient (schema 8); receipts from before show
    "Earlier".
  - **Support**: a ticket attached a hard-coded sample log (an example email, phone number and
    IP) and the screen said "Sent" before anything left. The app keeps its own log of this run
    (`backend::applog`: info and above, in memory only, at most 24 hours and 2,000 lines,
    scrubbed by `crash::scrub` before the user previews it); the screen waits for the server.
    Appeals likewise.
  - **Accounts**: the account page showed a made-up username link and a "Switch accounts" whose
    other account ("Radu (Work)") would have replaced the published profile. The link is the
    server's (`username::make_link` at sign-up); one device holds one real account, said
    plainly, until app-core keeps a store per account. A failed account report is said.
  - **Things real accounts kept in memory only**: chat themes ride in each chat's state record
    (`t=`); stars in `c/<chat>/stars`; "mute nudges" in `c/<contact>/nudges`; broadcast lists
    and profile links as synced settings (`s/broadcasts`, `s/links`). The demo's broadcast
    list, profile link and child's name ("Maria") are no longer a real account's defaults.
  - **Scanning**: New chat's "Scan QR code" and the first run's "Scan a friend's code" were a
    frame and a timer that "found" Ana; both use the camera now and open the scanned username
    or group link. The page shows the user's real username link.
  - **Hidden with an explanation**: WhatsApp chats need the bridge Prompt 14 builds after a
    legal review: a real account's WhatsApp page says so, and nothing links. A second account
    on one device: "isn't available yet".
  - **Smaller**: the backups "Sign in again" opens the destination chooser instead of toasting
    "Signed in"; a real video keeps only its player's controls (not the demo's scrubber); the
    returning-device step refuses on a device that already has an account; username
    suggestions check only the form (the claim asks the server); invite codes come from the
    server only; plan and pack fallbacks are the demo's only; group create's Share opens the
    share sheet.
- Evidence: `apps/ui` `cargo test --lib` (226, new: link limits' summary, the edit window,
  dropped files' paths, the app log); `songbird-app-core` (48, new: accepted marks and the
  schema-8 migration, receipt times, deleting and clearing chats).
- Consequences: app-core schema 8 (two migrations' worth of columns, forward only). Not done
  here, for later: the attachment sheet still offers Event and Contact cards in real chats,
  which fail honestly ("can't be sent in this chat yet") until app-core carries them; group
  member lists for groups joined by Welcome still come only from what the device saw; a chat
  scene is the user's own view (members aren't told). Comments that still called the device's
  keys a stand-in were stale (the vault seals them under the platform's secure store, D-0172)
  and say so now. Needs the end-to-end check on two phones:
  requests, group roles and policy, link limits, and group reports against a server.

## D-0183 — What the first real-device call found

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Context: the first test between a real iPhone and a simulator, on a LAN copy of the backend.
- Decision (each a fix in the app):
  - **Accounts and stores**: a device signing up a second account reopened the first account's
    message store, so it never published its keys or device list and no one could reach it.
    Forget now erases the store (its key first, then the files) with the contacts' names, and
    a store another account left is reset at start.
  - **Video**: a group or link call never opened the camera (only the one-to-one corner
    self-view did), so it published an empty video track: black for everyone, and the user's
    own tile showed initials. The call's stage now owns one camera session; the user's tile
    shows its live preview and its frames go to the call. And a call never asked for camera
    access: on a fresh install the camera waited, with no prompt, for a button the call
    screen doesn't have. Turning the camera on now asks; refused, it goes off and says where
    to allow it. Checked on an iPhone: its camera seen live, decrypted, on the other device.
  - **Video on phones**: frames were NSH images, each encoded to PNG and decoded again and
    loaded asynchronously: they lagged and blinked. A native view, `songbird/video` (iOS: a
    CGImage on a layer; Android: a reused bitmap), now takes each decoded frame straight from
    the decoder's thread, at 24 a second. Call tiles rebuild only when what they show changes
    (they were rebuilt with every audio-level update), and the user's camera preview is made
    once: iOS aborts the app when a second preview layer attaches to a camera session, which
    crashed calls.
  - **Names**: the user's own profile lived in memory only (empty after a restart); it is kept
    in the vault. Contacts' names (the username typed, the name their profile gives) are kept
    too, so a restart no longer shows "Songbird user …". A call link's name goes from its admin
    to each person who joins, sealed under the link, over the call's data channel; it is in
    neither the URL nor the server.
  - **Time**: the clock was the demo's fixed Tuesday 17 Nov 2026, 10:24, so real messages
    showed made-up times. Times now count from the app's start and show in the device's time
    zone; tests keep the fixed day.
  - **Links**: Songbird's call, group and username links open in the app, not the browser.
  - **History and screens**: a call that never connected is "Couldn't connect", not "No
    answer"; the first run no longer opens the demo's welcome chat ("Chat not found"); a
    username no one has says so; every empty state grows from its own size (`flex_1`'s zero
    basis collapsed it in scrolling pages, its words over what followed); the Server connection page says what the server carries and can't read.
  - **Development builds** may trust one extra certificate authority, set when built
    (`SONGBIRD_DEV_CA`), for a test server on a local network; release builds never set it.
  - **Hanging up**: ending a call left the device in the room: the others kept its tile and
    heard of no leave, and the room kept its connection until the server timed it out. Muting
    a track (the Mute and camera buttons too) has LiveKit spawn the server's request on the
    current Tokio runtime, and the app's UI thread has none: it panicked there. A call and its
    video senders now keep the runtime they were made on and enter it to mute. Ending a call
    mutes the microphone and camera at once, then leaves in the background, its statistics and
    the leave each bounded (1 s and 5 s) so a dead network can't hold it. In group and link
    calls, someone leaving is said ("… left the call") as well as their tile going.
  - **Second round, two iPhones driven by VMPal**: onboarding's Continue sat under the keyboard
    (the steps now keep their actions on its edge); a toast raised by a closing screen never
    went (its timer died with the screen; it is detached now); every choice in the share sheet
    only closed it (the next sheet opened while it was leaving, and a picker's task died with
    the tile: the choice now runs once the sheet has gone); the profile's avatar ignored a new
    name; an account from before the profile was kept showed no username; and a real account
    started from the demo's settings (PIN on, WhatsApp linked, invites it never had, a made-up
    username link and second account). A preview build may name a LAN backend at build time
    (`SONGBIRD_DEV_SERVER`), so a fresh phone reaches it before sign-up.
  - **Third round**: call-link calls now reach the call history (under the link's name); a group
    the server didn't create is removed and the user told, instead of staying a chat whose every
    message fails; group screens' action bar rides on the keyboard; a contact with no known
    username shows none (not "@"); New chat says "No contacts yet" before any search. Groups
    need the API's clustered send path (`[api.send]`, Iggy), which neither the LAN test nor
    `deploy/dev-vps` runs: they are tested on a production-shaped environment.
  - **Fourth round, a three-way call**: turning the camera on crashed the iPhone that asked for
    camera access (the preview re-attached its layer to the same session; it now ignores a
    repeated session). Remote video lagged: every decoded frame was converted before the frame
    limit dropped it, and every shown frame rotated on the CPU, so a slow screen fell behind;
    now only the newest frame is converted, iOS turns the layer instead of the pixels. A link
    call's header read its title once and kept "Call link"; it follows the admin's name now.
  - **Replies and photos**: a reply reached the other side without its quote: the app sent plain
    text and showed every stored message with no reply. A reply now goes as a `Quote` naming the
    quoted message (author account and ID) with its words (`Messenger::send_reply`, 1:1 and
    groups), and a received one shows the message it answers (`messenger::quote_in`). A photo
    showed only once tapped: the bubble chose between the real photo and the demo's illustration
    on a check that isn't reactive, so a photo still sending stayed blank; it now shows the
    photo whenever this device has it, and this device's own photos load from its store.
- Consequences: a development backend needs `[api.media]` (or every attachment download answers
  503: photos are sent but never received), `[api.profiles]`, `[api.storage]`,
  `[api.requests]` with `[delivery.requests]`, and `[delivery] franking_key`, or profiles,
  message requests and first messages are refused (the LAN test lacked them).
  `scripts/dev-app-backend.sh` should gain them. Ringing one-to-one calls need Iggy.

## D-0181 — Passkeys on Windows

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - Windows makes and uses passkeys through its own WebAuthn (`webauthn.dll`, Windows 10 1903
    and later): the system's Windows Security dialog chooses Windows Hello, a security key or a
    phone nearby. Discoverable credentials, user verification required, no attestation, ES256
    then RS256. The dialog is modal, so it runs on its own thread, owned by Songbird's window.
  - Windows binds no app to a domain, so the app writes `clientDataJSON` itself, as a browser
    on the relying party's site would: `type`, the challenge, `origin` `https://<rp_id>`,
    `crossOrigin` false. The server checks the origin against `[api.keys.devices] origins`
    like a browser's; with the site's origin there, Windows needs no extra entry.
  - Cancelling answers Cancelled (`ERROR_CANCELLED`, which the dialog's Cancel gives on
    Windows 11 25H2, or `NTE_USER_CANCELLED`); any other refusal, Not allowed.
  - `apps/device/examples/passkey.rs` makes one and asserts with it against a test relying
    party, to check a real system.
- Consequences: Account → Passkeys and linking with a passkey now show on Windows. Linux still
  has no system passkeys (no platform API); it keeps the PIN.

## D-0180 — Sharing the screen from a phone

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - **Android**: MediaProjection. Share screen shows the system's own "start recording or
    casting" prompt; on yes, a foreground service (type `mediaProjection`, as Android 14 asks)
    takes the projection, mirrors the display into an `ImageReader` at most 1280 pixels on the
    long side, and hands each RGBA frame, at up to 15 a second, to Rust in place. Its
    notification says the screen is shared and has Stop sharing.
  - **iOS**: a ReplayKit broadcast upload extension (`apps/ios/ScreenShare`), the only way iOS
    lets an app share more than itself. Share screen opens the system's broadcast sheet with
    Songbird's extension chosen; once the person starts it, the extension scales each frame
    (vImage, NV12, at most 1280 pixels, 15 a second) and sends it, with its orientation, over a
    Unix socket in the app group's container (`group.chat.songbird.app`, mode 0600), which only
    Songbird's own processes reach. The app listens only while a share is starting or running.
  - In the call, the frames go out as the screen-share track, end-to-end encrypted like the
    camera (`Call::share_frames`). Nothing is recorded or kept. Stopping in the app ends the
    system's capture; stopping from the system (the notification, the status bar) takes the
    track out of the call and the app says so.
  - Phones share the whole screen (the system offers nothing finer); desktops keep their
    screen-or-window choice.
- Consequences: on a device, the iOS app and the extension need the App Group in their
  provisioning profiles (the notification extension needs it already). The simulator can't
  broadcast, so iOS sharing is checked on a device.

## D-0179 — App icons: the artwork, and changing it for real

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - **Artwork**: Songbird's feather (Lucide, ISC, the glyph the app already draws) on four
    grounds from `theme.json`: Songbird (primary), Night (the call screen's), Paper and
    Lavender. The masters are SVGs in `apps/ui/assets/icon`; `scripts/render-icons.sh` renders
    them with macOS's own tools: full-bleed and opaque for iOS and Android (the system masks),
    and Apple's rounded square with its margin for macOS, Windows and Linux. Before this the app
    had no icon at all; `nsh.json` now gives one per platform.
  - **Changing it** (Appearance → App icon, Plus): iOS's alternate icons, compiled into the
    app's asset catalog by `apps/ios/alternate-icons.sh` (NSH packages the main icon only);
    Android's adaptive icons as vectors (with the monochrome layer for themed icons), one
    launcher alias per icon, the chosen one enabled; on macOS the Dock's icon and on Windows
    the windows' and taskbar's, while Songbird is open (changing the bundle's or executable's
    icon would break its signature), set again at every start. Linux desktops take the icon
    from the launcher entry, which an app shouldn't rewrite: the choice isn't shown there.
  - The tiles show the icons' own artwork, not theme-tinted drawings, so the preview is what
    the system shows in light and dark. The choice stays a synced setting; each device applies
    it at start-up, and the main icon comes back when Plus ends.
  - **The main thread**: NSH runs the app's code on its engine thread on every platform, so the
    Apple calls that checked for the main thread and gave up never ran from the app: macOS
    screen protection, iOS's recording check, location, push registration, CallKit, passkeys.
    They now run on the main queue (`apple::on_main`); the recording check reads UIKit's answer
    there and the app's one-second poll sees it.
- Consequences: an App Store build runs `alternate-icons.sh` before signing, like the
  simulator build. Changing a master means running the render script and committing its PNGs.

## D-0178 — Buying a plan in the App Store and Google Play

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - **iOS and macOS** buy with StoreKit 2 (`apps/device/swift/Store.swift`, built by the device
    crate's `build.rs` with `xcrun swiftc` into a static library, called from Rust through two
    C functions). **Android** buys with Google Play Billing 9.1.0 in the Gradle host
    (`chat.songbird.store.PlayStore`). Windows and Linux keep the EU provider (D-0129).
  - The plan sheet chooses the interval; Subscribe opens the store's own sheet. Its proof, the
    signed transaction (`{"apple": jws}`) or the purchase token (`{"google": token}`), is kept
    in the vault and is the proof `POST /v1/billing/tokens` takes instead of the subscriber
    secret; tokens are fetched and redeemed as before (§14.4). While billing hasn't confirmed
    the purchase (402), the app retries every 5 s for 15 minutes.
  - **Restore** asks the store for the account's current subscription (StoreKit's current
    entitlements, Play's `queryPurchasesAsync`), keeps its proof and fetches this month's
    tokens. Billing verifies and acknowledges the purchase with the store itself.
  - No appAccountToken and no obfuscated account ID: the store never learns the Songbird
    account, and billing never learns it either.
  - Product IDs, the same in both stores: `plus.monthly`, `plus.yearly`, `family.monthly`,
    `family.yearly`. Before this, buying on a phone opened the EU provider in the browser, which
    the App Store and Play don't allow for digital subscriptions, and Restore did nothing there.
  - Apple's Swift runtime is in the OS; the app links it from `/usr/lib/swift` (an rpath in
    `apps/ui/.cargo/config.toml`, as Xcode sets for any Swift app).
- Consequences: the products must exist in App Store Connect and the Play Console, with
  billing's App Store Server API key and Play service account configured; until then the store
  says the plan isn't offered, and the app says so. A Mac build sold outside the Mac App Store
  can't use StoreKit; it would need the EU provider instead (decide with distribution).

## D-0177 — Passkeys on the device; the IP setting that wasn't one

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - **Passkeys** are made and used by the system's own sheet: AuthenticationServices on macOS
    and iOS, the platform CredentialManager on Android 14+ (no Play Services library; older
    Android has no passkeys here). Adding one (Account → Passkeys) asks the server for a
    challenge, makes the passkey, registers it (`PUT /v1/account/passkeys`) and lists the
    account's from the server; removing one deletes it there. A device being linked can answer
    the factor with a passkey instead of the PIN: an assertion over
    `link_challenge(transcript)`, as the server checks. The relying party a new device uses is
    the server's web domain (the api host without its first label). Before this, "Add a
    passkey" waited a moment and added a made-up entry.
  - **"Protect IP address in calls"** did nothing, and needn't: every call's media goes
    through Songbird's call server, so the people you call never see your IP address. The
    toggle became a plain statement of that.
- Consequences: the system binds passkeys to the domain: the iOS app needs the
  `webcredentials:songbird.chat` entitlement and `apple-app-site-association` (team ID), the
  Android app `assetlinks.json` (signing key), and `[api.keys.devices]` the apps' origins.
  Until then the system refuses, and the app says so. Windows Hello passkeys (webauthn.dll) and
  Linux have none yet. (Windows since: D-0181.)

## D-0176 — Calls and push on phones

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - **Call audio**: Android asks for the microphone before a call joins (and before a voice
    note records); without it the call still joins and says why nobody hears you. A call puts
    Android in its communication mode; "Speaker" routes the sound to the loudspeaker
    (`setCommunicationDevice` on 12+, `setSpeakerphoneOn` before) or on iOS overrides the audio
    session's port; the call's end puts both back.
  - **iOS incoming calls**: PushKit and CallKit in the device crate. A ring's VoIP push carries
    nothing (§9), and iOS requires every VoIP push to show a call, so each one reports a call
    from "Songbird" at once; the app connects, and the offer names the caller
    (`reportCallWithUUID:updated:`), or after 30 s without one the call ends as failed. Answer,
    end and mute on the system's screen act on the app's call; answering in the app ends the
    system's call (answered elsewhere). While a CallKit call runs, WebRTC's audio waits for
    CallKit's audio session (`RTCAudioSession` manual audio), as Apple requires; other calls
    are unchanged. The PushKit token joins the APNs token in `PUT /v1/push`. Info.plist:
    `UIBackgroundModes` voip, audio, remote-notification.
  - **Android push**: UnifiedPush through the user's own distributor (connector 3.3.6,
    Apache-2.0, with kotlin-stdlib and Tink; pinned by SHA-256 in Gradle's verification
    metadata), registered as Web Push. A ring and a message are the same wake-up (§9): in front,
    the connection already has them; otherwise one notification ("You may have new messages or
    a call") opens the app, which connects and fetches.
- Consequences: real APNs and PushKit tokens need the push entitlement and a provisioning
  profile; FCM needs the Firebase app's configuration (`google-services.json`) from the
  owner's console; a ConnectionService call screen on Android would need a push that tells a
  ring from a message, which §9 deliberately doesn't. Screen sharing on phones (ReplayKit,
  MediaProjection) stays undone.

## D-0175 — Mobile builds; libwebrtc per target; the APNs token

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - **Mobile builds** need CMake and `bindgen` (aws-lc-sys has no pregenerated bindings for the
    iOS simulator; `LIBCLANG_PATH` is Xcode's), and for Android JDK 21, the SDK and NDK 28.
  - **libwebrtc per target**: NSH packages a phone app together with a host tool built for the
    Mac, and `webrtc-sys` read one `LK_CUSTOM_WEBRTC` for both. LiveKit's `webrtc-sys-build`
    0.3.21 is vendored (`apps/vendor/webrtc-sys-build`, Apache-2.0, `PATCH.md`) with one
    change: `LK_CUSTOM_WEBRTC_<target>` first. `scripts/fetch-libwebrtc.sh` exports both, so
    every target still links only its pinned, checksum-verified archive.
  - **SQLCipher off Apple**: `scripts/build-aws-lc-libcrypto.sh` builds AWS-LC's libcrypto for
    the target from the very source `aws-lc-sys` ships (CMake, the NDK's toolchain) and exports
    `<TARGET>_OPENSSL_LIB_DIR`/`_INCLUDE_DIR`, which `libsqlite3-sys` reads per target (the
    D-0137 step; no OpenSSL anywhere). Android builds arm64-v8a only (LiveKit's libwebrtc), with
    the NDK's clang for API 26 named for C and C++ crates. The Android libwebrtc archive has
    headers that differ only in case; the fetch script overwrites them on a case-insensitive disk.
  - **Verified**: the app runs on the iOS simulator and the Android emulator (arm64, API 36).
  - **Screen sharing on phones** needs ReplayKit or MediaProjection: the desktop capturer is
    built for computers only, and the call screen hides "Share screen" on iOS and Android.
  - **APNs token**: NSH's app delegate doesn't take the token callbacks, so the device crate
    adds them to its class at run time (`class_addMethod`, which never replaces a method NSH
    has), then asks UIKit to register; the token goes to `PUT /v1/push` (`{"apns": {"token"}}`)
    once the account is connected. Real tokens need the push entitlement and a provisioning
    profile (the Apple account steps).

## D-0174 — Saving photos and videos; the device's location, once

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - **Saving**: the viewer's Save and "Save to photos" (received photos and videos, as they
    arrive) save the decrypted file: to the Photos library on iOS (add-only access: Songbird
    can't read the library), to the shared Pictures and Movies collections on Android
    (MediaStore, `Songbird` in them; Android 8 and 9 ask for storage access first), and to
    Pictures › Songbird on macOS, Windows and Linux (never over an existing file). View-once
    media are never saved. The file name is cleaned of any folder.
  - **Location**: "Use my location" in the place picker centres it on where the device is: one
    fix, asked at that moment, permission while using the app only (CoreLocation, Android's
    LocationManager, the Windows Geolocator, GeoClue). Nothing tracks or runs in the
    background; the place still goes only where the person sends it.
  - Info.plist gains the location, photo-add and Face ID reasons; macOS the location
    entitlement; Android the location permissions and storage access up to Android 9.
- Consequences: alternate app icons stay undone: the app has no icon artwork yet (not even its
  main icon), and NSH packaging builds a single app icon set. (Done since: D-0179.)

## D-0173 — Screen protection and the app switcher cover

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision: "Block screenshots" keeps Songbird out of screenshots and recordings where the
  system allows: Android `FLAG_SECURE`, macOS `NSWindowSharingNone`, Windows
  `WDA_EXCLUDEFROMCAPTURE`, applied again every second to windows opened since. iOS lets no
  app block screenshots: there the setting says so, and a cover hides the app while the screen
  is recorded, mirrored or shared (`UIScreen.isCaptured`). Linux has no such API, so the
  setting isn't shown there. "Hide content in app switcher" (iOS and Android only, where the
  switcher shows a snapshot) covers the app whenever it isn't in front, and on Android 13+
  also blanks the recents thumbnail without blocking screenshots. The cover has no motion: it
  must be whole in the frame the system snapshots.

## D-0172 — The device's own services: device secrets in the secure store; biometric unlock

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision: a new crate, `apps/device` (`songbird-device`), holds every call into the
  platforms' own services, like `songbird-camera` (D-0110): objc2 and Security.framework on
  Apple, JNI to `chat.songbird.device.DeviceBridge` in the Gradle host on Android, the `windows`
  crate on Windows, D-Bus on Linux. `unsafe` stays in its platform modules.
  - **Device secrets at rest** (the identity and device seeds, the message store's key, the
    recovery key, the profile key, the records' replica, the passcode's hash, the subscriber
    secret, Family and seat tokens, support tickets, supervision links, the backup
    destination's sign-in): encrypted in app storage under a **vault key** (AES-256-GCM, the
    key name as associated data), which the system keeps: the Keychain (iOS: this device only,
    after first unlock, never in backups; macOS: the login keychain, as a development build
    can't use the data-protection keychain), the Android Keystore (a non-exportable AES key,
    StrongBox where present, wraps it), DPAPI (wraps it), the Secret Service. Values written
    before are encrypted on first read. A Linux without a keyring keeps them as before, and
    the app can tell (`vault::protected`).
  - **Biometric unlock**: "Unlock with Face ID / Touch ID / fingerprint / Windows Hello" in App
    lock, turned on only after a match. The lock screen prompts at once and on a button; a
    miss counts nothing against the passcode's tries, and the passcode always works. Linux has
    no system biometrics, so the option doesn't show there.
- Consequences: the D-0165 note (secrets in app storage until the keychain) is closed.

## D-0171 — Audits on the device; the new device gets the log key; dead leaves go

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - **Audits.** The KT publisher records every epoch's root as it publishes (and the current
    one first on each pass, so a crash leaves no gap); `POST /v1/kt/roots` serves them. When a
    device's head moves forward it checks akd's append-only proof over those roots, whose two
    ends must be the signed heads' roots; a failure is a fork, noticed and refused.
  - **Pinned log keys.** Release builds carry the log and VRF keys
    (`SONGBIRD_KT_LOG_KEY`, `SONGBIRD_KT_VRF_KEY` at build time); a release without them checks
    nothing rather than trust the server. Development builds pin the first keys they read.
  - **The new device's log key and title.** When a member account's new device joins, that
    account's other devices send a `DEVICE_JOINED` group update (a new kind, 13) carrying the
    change log's key and the title; no line shows.
  - **Dead leaves.** After following its account's new device, a device removes every leaf
    whose device no member account's signed list names (read fresh), never its own. Only lists
    it verifies count, so the server can't make it remove a device someone still lists.
- Consequences: the D-0167 and D-0168 gaps are closed. Calls through the proxy, keychain storage
  of device secrets, and client-side parental rules on modified phones stay as they were.

## D-0170 — Crash reports: opt-in, scrubbed, sealed, unlinked

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision: a panic hook writes one report on the device: version, platform, the UTC day, the
  panic's message and place, and Songbird's own function names on the stack, each scrubbed
  (quoted text, IDs, long numbers, tokens, usernames, emails, URLs and paths replaced; only a
  `.rs` file name and line kept). At the next start it goes only if "Send crash reports" is on,
  as an **unsigned** support ticket of kind `crash` sealed to the support key (the server
  keeps ciphertext, no account, no device; signed crash tickets are refused); either way the
  file is deleted. The support channel's throttle and 90-day deletion apply.
- Consequences: staff read crash reports with the support key, like tickets.

## D-0169 — A cancelled renewal can be resumed

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision: `POST /v1/billing/mollie/resume` turns renewal back on while the paid period lasts.
  Mollie can't reactivate a cancelled subscription, so billing starts a new one on the
  customer's mandate, its first charge the day the paid period would have renewed (never
  before tomorrow): nothing is charged twice. One resume per paid period at a time; cancelling
  again allows another. Refused when revoked, expired (buy again), already renewing, or when
  Mollie refuses the mandate (pay again by checkout). If recording fails, the new subscription
  is cancelled at once. StoreKit and Play resume in their own pages (native hosts, later).

## D-0168 — Key transparency checked on the device; security notices shown

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision: app-core checks the log (PROTOCOL §4.9) with akd's own verifier: the log's keys
  are pinned on first read; every signed head is checked and must move forward (an older
  epoch, or the same epoch with another root, is a fork); whenever a device accepts a newer
  signed device list (a contact's or its own) it verifies a lookup proof that the log publishes
  exactly that list. A list the log hasn't published yet is checked again with the next fetch;
  the same list contradicted twice is noticed. New devices on an account the device already
  knew are noticed too. The app shows: a line in the contact's chat for their new devices or a
  list the log doesn't vouch for, a warning for the user's own new devices, and a lasting
  problem banner for a fork. The A2 gate now runs with the real log.
- Consequences: audit proofs need every epoch's root, which no endpoint serves one by one, so
  devices rely on forward-only heads and leave audits to auditors (`POST /v1/kt/audit`). The
  log's keys are trusted on first use until release builds ship them pinned (A12).

## D-0167 — A new device joins its account's groups by external commit

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision: every device keeps an encrypted record `g/<group ID hex>` per group the account is
  in (§10.2); a device that finds one for a group it isn't in joins by external commit through
  `POST /v1/groups/commit` (§6.3 rule 5: a listed device of an account in the group, removing
  nothing). Members follow such a join only when the joiner is on the signed device list of an
  account that already has a device in the group, checked from lists they verify themselves, so
  the server can't slip a device in under someone's account. No line shows in the chat (it's
  the same person). A restore joins the restored groups the same way. Leaving or being removed
  deletes the record.
- Consequences: the joining device doesn't get the change log's key until the next key handoff
  (D-0156); the dead leaf of a reinstalled device stays until a member removes it (§6.3).

## D-0166 — The parent's app-side rules are enforced on the child's app

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision: the child's app keeps the signed policy (checked against the key scanned at linking
  at every read; a newer version only; fetched at start and every 30 minutes) and enforces the
  sealed client rules (PROTOCOL §10.6):
  - **Calls only from contacts:** an offer from someone who hasn't shared their profile with
    the child is answered busy.
  - **Nudges off:** none shows, none can be sent.
  - **Quiet hours:** no notifications inside the window, in the device's local time.
  - **Each new contact needs approval, in person:** starting a chat with someone new shows a
    code (`SONGBIRD:APPROVE:<account>:<username>`); the parent's phone scans it and shows eight
    digits, `HMAC(HKDF(link secret, "contact-approval"), child ‖ contact)`, which the child
    types. Nothing goes through the server, so it never learns who parents whom or who is
    approved. Five wrong codes make the next try wait a minute, doubling. Approvals stay on the
    child's device until supervision ends.
  A policy that ends supervision (or its date passing) lifts every rule and forgets approvals.
- Consequences: these rules are the child's app's to enforce, as §10.6 says: a child who
  modifies their phone can get around them. The server-enforced flags (no requests, group
  approval, hidden) hold regardless.

## D-0165 — Backups hold app-core's chats; schedule, media and a second copy are real

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - **What a backup holds** for a real account: every chat and message app-core keeps, as its
    `Content` protobuf with real IDs (PROTOCOL §11.5), read on the backup's own thread from a
    second connection to the SQLCipher store (WAL lets it read while the app writes). Before
    this, backups held only what the screen showed, as text, and restored into the screen alone
    (gone at the next start). A restore writes chats, messages and files back into app-core,
    holding app-core's lock so the store isn't opened twice, then shows them.
  - **Never in a backup:** disappearing messages (their timer is a promise to the whole chat),
    view-once messages, deleted ones, sessions, keys.
  - **Include media** puts the files this device has into the backup (deduplicated by the
    format); off, messages keep their pointers only.
  - **Frequency** runs backups: checked a minute after start and every ten minutes; a backup is
    due a day, a week or 30 days after the last.
  - **A second destination** gets the same content after the main one; its failure is reported
    without undoing the main backup. Rollback state (§11.4) is kept per destination, since
    each place has its own generations.
  - **The settings are kept on this device** (they weren't: a restart turned backups off): on,
    destination, media, frequency, second copy, last time and size (both real now; the size was
    a made-up "1.2 GB"). The destination's sign-in sits with the device's other secrets and
    moves to the keychain with them.
- Consequences: a backup made before this restores as before (its IDs are the app's own); a
  restored group shows its history but needs a re-add or external commit to send again (§6).

 to Songbird's hosts goes through the proxy too

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision: with a proxy set, the app's HTTPS requests to Songbird's own hosts (api, media and
  the vault on it, billing) go through it like the connection (`songbird_client::https::Tunnel`:
  TCP and TLS to the proxy, the endpoint's TLS 1.3 inside, HTTP/1.1, redirects only to HTTPS
  and only through the proxy). Fail closed: an unreachable proxy, or one that doesn't carry a
  host, is an error, never a direct connection. Destinations the user chose for backups are
  reached directly, since a proxy is not an open relay. The proxy example adds billing's host.
- Consequences: before this, only the delivery connection used the proxy, and every HTTP
  request showed the user's IP address to Songbird. Calls still connect directly (WebRTC needs
  UDP, which the proxy doesn't carry); the proxy page says only that it hides the IP address
  from Songbird's servers.

## D-0163 — Chat-list state follows the account across devices

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision: each real chat's archived, pinned, muted-until, marked-unread and favourite state
  and the custom lists it is in are one encrypted record `c/<account or group ID, hex>/state`
  (PROTOCOL §10.2), last writer wins. Changes are written when the chat list changes; a sync
  from another device applies them. A chat this device has not written yet takes the synced
  state instead of overwriting it with its own defaults. Locked chats stay device-only: a lock
  protects whoever holds this device, and the passcode never leaves it.
- Consequences: the records server sees one more opaque record per chat that has state; it
  learns nothing of which chat (the logical key is inside the encrypted record, D-0102).

## D-0162 — Locked chats open with the app passcode; real storage and network usage

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - **Locked chats** open with the app passcode (the six digits kept only on this device as a
    slow hash, D-0101), with the lock screen's growing wait after wrong tries, served on the
    Locked chats page too. Locking a chat needs a passcode to exist; without one the user is
    sent to Privacy → App lock. Before this, "Unlock" opened them with a press. Face ID and
    fingerprints join with the native host projects.
  - **Manage storage** lists what app-core keeps on this device (every decrypted file in the
    SQLCipher store, by chat, with its real size, type and name) and deletes files from it (the
    messages stay). A real account no longer sees the made-up files.
  - **Network usage** counts what crosses the network on this device, by lane (messages,
    media, calls), kept on the device until reset: every HTTP request and answer (by its path:
    attachments, packs, GIFs, map tiles and storage URLs are media), every delivery-connection
    frame sent and received, and each call's bytes as WebRTC counted them on its transports
    (`Call::traffic`), added when the call ends. Header sizes are estimated (a flat 200 bytes an
    HTTP request and answer); bodies are exact.
- Evidence: `apps/ui` 214 tests (the lanes of URLs, the date); the app builds with every
  counter wired. Not exercised against a live session.

## D-0161 — Voice notes: a recorder on every platform, WAV, played receipts

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Context: D-0158 found that libwebrtc's audio device module does not record outside a call.
- Decision:
  - **`apps/recorder`** (its own workspace, no `unsafe`): the default microphone through
    `cpal` 0.16 (Apache-2.0: CoreAudio on macOS and iOS, WASAPI on Windows, ALSA on Linux,
    AAudio on Android), one API instead of a native module per platform. Whatever the device
    gives is mixed to mono and averaged down (or repeated up) to 16 kHz, kept in memory as
    16-bit PCM, at most 10 minutes; the level of the last 100 ms; at the end a waveform of at
    most 256 bytes and a WAV file. Nothing touches the disk before encryption.
  - **Why WAV, not Opus**: no codec library to vendor and review, played by every platform's
    own player; 32 KB a second (a minute is about 1.9 MB, inside the attachment limits). An
    Opus encoder can come later without changing the protocol (the pointer's content type says
    what it is).
  - **Sending**: the composer's record button records in real chats (the system asks for the
    microphone the first time, with the purpose string added to `nsh.json` in D-0152); release or
    Send sends a `FLAG_VOICE_NOTE` attachment with its duration and waveform, to a 1:1 chat or a
    group; under half a second is not sent; deleting or sliding away discards it.
  - **Receiving and playing**: a voice note is a voice note in the chat; it plays in the
    platform's audio player (from a decrypted copy in the app's `media-playing` folder, D-0158),
    its bar moved by the player's own progress events, at the chosen speed, then the next unplayed
    note; the bubble draws the waveform the sender measured. Playing a received note keeps it
    played and sends the author a played receipt (`Messenger::mark_played`).
- Evidence: the recorder's unit tests (48 kHz stereo to 16 kHz mono at the right level, slower
  devices brought up, the WAV header, the waveform's bounds, the 10-minute stop); a live capture
  on this Mac (two seconds recorded, a WAV and a 256-byte waveform); `gate_a2::a_voice_note_
  arrives_with_its_waveform_and_is_marked_played` against the real stack (flag, duration and
  waveform arrive; the file opens; the played receipt reaches the sender); the A2 gate (19) and
  `apps/ui` (213) pass. `cargo deny` passes licences, bans and sources for the recorder.
- Not exercised: recording inside the packaged app on iOS, Android, Windows and Linux (cpal
  builds there; Linux needs `libasound`'s headers to build; iOS needs the record audio session
  category, which cpal sets for an input stream).

## D-0160 — Broadcast lists, presence and nudges on the real backend

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - **Broadcast lists** send: a list's message goes to each person separately, as a 1:1
    message in their chat with the user, and only to people who shared their profile key (the
    lists' own promise: "only people who saved you as a contact get it"); the others are counted
    and named in the toast. Lists can hold real contacts (the picker offered only demo ones), and
    New chat → New broadcast list now makes the list it announced. Sending each person a direct
    message (rather than one send in the broadcast lane) keeps each copy in its own chat; the
    broadcast lane's single send is not used yet.
  - **Presence** (§10.5): the presence rules already in the app (`Presencer`) now reach real
    contacts: app-core lists the contacts who shared their profile key with their devices and
    access keys (`presence_peers`), seals each payload for each device in its Signal session
    (`seal_for`), and the app sends the sealed batch as before. Presence received updates the
    contact, and a contact who asks gets one answer. The contacts are read when app-core opens
    and every five minutes.
  - **Nudges** go sealed per device in the attention class (`Messenger::nudge`, new
    `Net::attention`), and are taken only from it (`receive_attention`): the same payload as an
    ordinary ephemeral event is not a nudge. A nudge shows unless nudges are off globally or for
    that person, or they are blocked. A real nudge is a line in the chat, never a stored message;
    the demo's "nudge back" stays in demo chats only.
- Evidence: `gate_a2::presence_and_nudges_reach_contacts_sealed` (presence reaches exactly the
  contact who shared a profile key; a sealed presence arrives as it was sent; a nudge arrives
  only through the attention class) and the whole A2 gate (18); `apps/ui` 213 tests.
- Not exercised: `PUT /v1/ephemeral/sealed` from the app (P09's gate covers the endpoint).

## D-0159 — Sticker packs on the device; stickers in real chats

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - **Installing** from `https://songbird.chat/pack#<id>.<key>` (§7.4): app-core fetches the
    manifest and every asset with no account, opens each with keys derived from the pack key,
    checks each asset against the manifest's commitment, and keeps the pack (key, manifest,
    assets) in the SQLCipher store (schema 7). Packs are listed, reordered and removed there; a
    real account starts with none (the sample packs are the demo's).
  - **Sending** an installed pack's sticker carries the pack ID, key and emoji, and the asset as
    an encrypted attachment (`StickerRef.data`), so the receiver needs nothing installed; the
    receiver shows the artwork.
  - **The built-in "Songbird friends" pack** is emoji: its stickers carry a fixed public pack ID
    (`songbird-friends`), an all-zero key that hides nothing, and no data; each device draws
    the emoji. Before this, built-in stickers could not be sent to real chats.
  - The UI's pack link format was not the protocol's (`/pack/<id>#<key>`); it is now.
  - Received videos and view-once messages are registered as media (D-0158 had missed it, so
    they could not be opened).
- Evidence: `gate_a2::sticker_packs_install_from_a_link_and_stickers_travel` (a pack made on
  the server as P06 makes it, installed from its link with every asset checked; a sticker
  reaches someone with nothing installed, with its image; a built-in sticker; removal);
  `apps/ui` 214 tests.
- Consequences: making a pack on the device (uploading one's own artwork) is not offered yet.

## D-0158 — View-once photos and videos; real video playback

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - **View once** (`Message.view_once`, §5): a "View once" attach option sends one photo; the
    sender keeps no copy to view again. A receiving device reads the file, deletes it from its
    store at once (and refuses to fetch it again), and shows it in a viewer that keeps no copy;
    the message then reads "Opened" on that device. A view-once video plays from a copy in the
    app's own data folder that goes when the viewer closes.
  - **Videos** received in real chats are videos (not files); the media viewer plays them in
    the platform's player with its own controls, from a decrypted copy in the app's data folder
    (`media-playing`, emptied whenever app-core opens; the player needs a file). Real photos in
    the viewer are the photos themselves (the viewer showed the demo illustration for every
    message before).
- Not done: voice notes. libwebrtc's audio device module does not record without a call's send
  stream (tried: a local track from the platform's audio delivers no samples, and recording
  fails to start for a process without microphone access); recording needs each platform's own
  recorder, a native module like the camera's.
- Evidence: `gate_a2::a_view_once_photo_is_shown_once_then_gone` (the sender keeps nothing; the
  receiver reads it once; after that it is gone and cannot be fetched again); the A2 gate (16)
  and `apps/ui` (214) pass.
- Consequences: a decrypted video exists on disk, inside the app's container, while it plays.

## D-0157 — Retries: the outbox, group operations, offline sends

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Decision:
  - Messages a budget (429) or a busy server held back already waited in the outbox, but went
    out again only on a reconnect. The app now flushes the outbox every 15 seconds while it has
    entries, and updates each message's ticks.
  - A send that fails for want of a network keeps its message (status Sending) and its outbox
    entry instead of showing it failed; the flush sends it.
  - Group operations (add, remove, leave, answer a request) are tried up to four times, 2, 4
    and 8 seconds apart, when the failure may pass (409: another commit came first; 429; 503;
    the network). The core is unlocked in between, so the commit that came first is received
    and the next try starts from the new epoch.
- Evidence: the A2 gate (15) passes with the changes; not exercised against an induced 409 or
  429 (the test stack's budgets are raised for the gate).

## D-0156 — The group change log on the device

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent, within D-0070 ("ciphertext under a key the members share")
- Decision: a per-group random **log key**, made by the creator, kept in the encrypted store and
  handed to members in a group message (`GroupUpdate.log_key`, a new field 5): the "created"
  update, an update after each add, and one from any member that processes a join by link.
  Each commit a device makes (adds, removals, committed leaves, link-key settings) carries a
  version-2 bundle entry sealed under the key, bound to the group and the commit's epoch, and
  signed by the committer's leaf as §6.7 already required (the server checks the signature, and
  cannot read or forge an entry). "Member changes" reads the log, opens what it can and names
  people from the store.
- Rejected: the epoch's exporter as the key (no device that joins later could read anything
  before it joined, which is the log's purpose).
- Also fixed: `songbird-content`'s guard test refused the client-only app-core crate it was
  written before; client-only crates are now named, and nothing else may depend on them.
- Evidence: `gate_a2::the_change_log_is_written_encrypted_and_read_by_members` (the creator's
  key reaches the member; the add is in the log with actor and subject; a removal is logged
  after it); the whole A2 gate (15) and P05 (14) pass.
- Consequences: a change naming more people than 2 KiB of ciphertext holds is left unlogged.

## D-0155 — Devices enforce group roles: verified member accounts

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent
- Context: roles (§6.6) were enforced only by the server; a device took any commit the server
  fanned out, because the MLS tree names devices, not accounts (D-0147 recorded the gap).
- Decision:
  1. `POST /v1/groups/state` ends with each member device's account, for members only.
  2. The device keeps a per-group device→account map (in the encrypted store), refreshed from
     that answer, and uses a pair only after finding the device in the account's signed device
     list (a device no longer listed is dead and has no account). The map is warmed on joining
     and after every merged commit, so a later removal can still be checked.
  3. Before merging a member's commit, the device computes the change in accounts (before,
     after, gained, lost, left, server removals) exactly as `ds` does and runs
     `roles::authorize`. A refused commit is not merged; the app says the device stopped
     following the group. A commit removing this device is accepted (the server merged it; the
     device cannot follow the group any further either way).
  4. Group messages from an account the roles do not let send are dropped; pins from an
     account that may not pin are ignored.
- Rejected: carrying accounts in leaf credentials (changes the credential every server and
  harness checks) or in each commit's change-log entry (unreadable to a device that joins
  later, and the log's key is not settled).
- Evidence: every A2 group test (creation, adds, removals, leaving, links, requests,
  communities, channels, calls, polls) passes with the check active (14); a joiner's verified
  map names the creator's device and account; P05 (14) and P07 (7) pass with the extended state
  answer.
- Consequences: a server can make a device refuse a valid commit only by leaving its committer
  out of the answer, which every member would notice; it cannot make one accept a commit the
  roles forbid. The change log ("View member changes") is still open.

## D-0154 — Disappearing messages, polls, pins, safety numbers, mutes and GIFs in real chats

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent, under the owner's no-mocks rule
- Decision:
  1. **One place for events** (`Messenger::apply_event`), used by 1:1 and group receive alike:
     reactions, edits, deletes, poll votes and closes, pins and timer changes. Before this, a
     group's reactions, edits and deletes were stored as empty messages. Sending an event to a
     group goes through MLS (`send_event` picks the group path for a group ID).
  2. **Disappearing messages** (§5.9): each chat's timer is kept (schema 6, `chat_timers`);
     every message and event carries it; a message goes `expire_timer_s` after it is stored on
     each device (with its files, reactions, votes, pins and franking proof). The app sweeps
     every 15 seconds. The UI's "90 days" choice is now "4 weeks": the protocol's longest timer
     (`MAX_TIMER_S`); a synced setting of "quarter" reads as 4 weeks.
  3. **Polls** (§5.8): a vote counts only for an open poll, for options it has, one unless it
     allows several; the highest counter wins; only the author closes it, and then only each
     voter's vote at the listed counter counts. The UI holds several choices (`mine` is a list)
     and offers "Close poll" to the author, "Final results" after.
  4. **Pins**: for everyone in the chat, 7 days (the protocol offers 24 hours, 7 days or 30
     days), only for a message of that chat.
  5. **Safety numbers from real keys** (D-0136's construction over both accounts' identity
     keys); "verified" kept in the store; a changed identity key, which used to block sending
     for good, can now be accepted from the safety-number screen (unverified until compared
     again).
  6. **Mute for 8 hours, 1 week or always**, lifted on time (checked every minute); backups
     keep when a mute ends.
  7. **GIFs** through the privacy proxy (`/v1/gifs/*`), in a GIFs tab of the sticker sheet in
     real chats; a GIF picked is fetched through the proxy and sent as an encrypted photo.
  8. **Mark all as read** marks every real chat read in app-core (and sends read receipts when
     they are on).
- Evidence: `gate_a2::timers_pins_polls_and_group_events` (a poll voted, a bad vote refused,
  closed and a later vote refused; a pin; a 5-second timer learnt by the other side and the
  next message gone from both devices; a group reaction and a multiple-choice vote arriving as
  events) and `gate_a2::safety_numbers_match_and_verification_is_kept` against the real stack
  (14 gate tests pass); `apps/ui` 214 tests.
- Consequences: built-in emoji stickers still cannot be sent to real chats (sticker packs from
  links are the next item); a group's pins follow no admin rule yet (roles on received commits
  and events wait for the device-to-account map).

## D-0153 — Call links on the device

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent, within the owner's design (D-0085 §2: Signal's link calls)
- Decision (`songbird_app_core::call_links`, `apps/ui/src/backend/calls.rs`):
  1. **Making a link**: a random root (the link, `https://songbird.chat/call#…`, new
     `songbird_proto::call_link`) and admin token; the server gets the link ID and admin token
     to hash (§8.7); the device keeps both in the SQLCipher store (schema 5, `call_links`). The
     Calls tab lists them; each can be copied, joined (as admin, skipping the lobby) or revoked
     (after a confirmation; the server ends its call for everyone).
  2. **Joining**: a link pasted into New call or New chat, or tapped in the list. With a lobby,
     the device's card waits (identity `lobby`, the device has none yet) and its place is asked
     again every 3 s until admitted (then the ticket) or turned away ("You weren't let in").
     Admins in the call see who waits (cards opened with the link key, unverified names unless a
     contact) and admit or turn them away.
  3. **Keys on the data channel, sealed in Signal sessions.** The message lanes refuse a
     stranger whose account is closed (reason 10), and a link call is mostly strangers, so the
     `sender_key` envelope (built by `link_key_envelope`, opened by the receiver's ordinary
     `receive`) travels on the room's data channel to that participant only. A key is used only
     if it came, over the session, from the account and device the sender's card names, for the
     card's identity; one that arrives before the card waits for it. Each participant draws a
     new key at the next index on every join and leave, installs it, sends it to everyone whose
     card arrived, and sends with it a second later.
  4. **The data channel is not LiveKit-encrypted in a link call** (`Call::join_with(…, false)`):
     LiveKit encrypts data packets under the sender's key, which a newcomer does not hold before
     the exchange that needs the channel. Everything sent there is sealed by the app instead
     (cards and other data under the link key, keys in Signal sessions); media stays encrypted
     under the sender keys. No hello is sent (it would name the device to the server in the
     clear; the sealed card does that job).
  5. **Names**: a contact's name once their key came from the device their card names; anyone
     else's card name marked "(unverified)", as §8.7 requires (anyone with the link can write
     any name). Link calls have no shared verification code; the sheet says why and points to
     safety numbers.
- Evidence:
  - `gate_a2::call_links_lobby_keys_and_revoke` against the real stack: a link with a lobby, a
    stranger waits, the admin sees his card's name and admits him, both get tickets to the same
    room with different identities; cards open only with the link key; a sender key reaches the
    other device in a Signal session naming the sender's device, though they are strangers; a
    turned-away joiner gets 404; a revoked link cannot be joined and the other link stays.
  - `apps/calls-media::a_link_calls_keys_arrive_by_data_and_unlock_media`: on the compose
    LiveKit, with the data channel not LiveKit-encrypted, a participant without the sender's key
    hears nothing, receives the key on the data channel, installs it and hears the sender.
  - App-core unit tests (cards, sealed link data, join answers); `apps/ui` 213 tests; the app
    starts.
  - Not yet exercised: two app instances in one link call through the UI.
- Consequences: the server learns, from the room's data channel, that participants exchange
  sealed blobs (as it would see message traffic); it reads none of them.

## D-0152 — Calls, part 3: the app's call screens on real calls

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent, under the owner's no-mocks rule
- Decision (`apps/ui/src/backend/calls.rs`, `features/calls`):
  1. **A call in a chat app-core owns is real.** Its phases come from signalling and the room,
     not timers: Calling until the ticket is in, Ringing (1:1) until the answer, Connecting until
     the other person is in the room, Connected; a group call is open as soon as the room is.
     Incoming offers ring for their own deadline, only from chats app-core owns (never a
     non-contact); an offer during a call answers "busy" (new `Messenger::busy_call`). Another
     of the account's devices answering stops the ring here. Whoever ends a 1:1 call tells the
     other side (hang-up, or decline while ringing); a ring that runs out ends as "No answer" or
     "Missed". New end lines: declined, on another call, no answer, couldn't connect / lost.
  2. **Keys without the core lock.** `Messenger::group_call_secret` gives the epoch secret and
     epoch; the media layer derives every sender key from it as newcomers arrive. Every commit
     in the call's group (received, or this device's own) installs the new epoch at once and
     sends with it a second later (§8.2).
  3. **Names are signed** (PROTOCOL §8.2 "Hellos"): a participant identity is unlinkable, so a
     group call's tiles would otherwise name nobody; any member could claim to be another if
     the hello were not signed by the device key and checked against the signed device list. A
     1:1 call's other participant can only be the person called (the only other key holder),
     and a hello naming anyone else is ignored.
  4. **Verification code from the key** (PROTOCOL §8.2): `songbird_content::call`'s
     `verification_code`, the same on both sides only with the same epoch secret.
  5. **Media in the UI:** the microphone through the platform's audio device module (macOS asks
     on first use; `NSMicrophoneUsageDescription` and the audio-input entitlement added); the
     self-view's camera session feeds the call's encoder (NV12 or BGRA); remote video shows as
     RGBA frames (`ImageSrc::rgba`, no encoding) at up to 15 a second, turned upright; a tile
     whose frames do not decrypt shows "Can't decrypt" and nothing of theirs; a ring around who
     speaks; the mic meter follows the level the room measures. Screen sharing uses macOS's
     system picker (elsewhere the first screen or window listed). The devices sheet lists the
     computer's microphones, cameras and speakers and switches to the one picked. Raised hands
     travel on the encrypted data channel.
  6. **Demo-only until real:** the demo's timed calls stay for demo chats; the Calls tab's "make
     it ring" rows and call links show only in demo builds until call links are real on the
     device (a link nobody can join must never be offered).
  7. **Build:** `apps/ui` links libwebrtc (`-ObjC` on Apple targets in `apps/ui/.cargo/config.toml`)
     and `apps/calls-media` refuses to build without `LK_CUSTOM_WEBRTC` (so `webrtc-sys` never
     downloads one unchecked).
- Evidence:
  - `gate_a2::calls_ring_answer_and_agree_on_keys` against the real stack, extended: equal
    verification codes; a hello verifies to its account, and fails for another identity or with
    a forged account; `group_call_secret` gives the same keys and code on both members; a busy
    reply reaches the caller.
  - `apps/calls-media`: the data channel carries a payload end to end; NV12 frames arrive as
    the right picture (three LiveKit tests pass).
  - `songbird-content`: codes agree only on the same secret; `apps/ui`: 213 tests, including
    frame rotation and participant IDs; the app starts with libwebrtc linked.
  - Not yet exercised: two app instances calling each other through the UI (the pieces each
    have their test; the end-to-end run needs two registered devices on screen).
- Consequences: call links on the device are next; the phone speaker route and the mobile
  builds of call media wait for the native hosts (P08).

## D-0151 — Calls, part 2: call media on LiveKit's Rust SDK, end-to-end encrypted

- Date: 2026-11-20
- Status: proposed (waiting for the owner); the SDK is the owner's choice (2026-11-20: "LiveKit
  Rust SDK")
- Decided by: owner (SDK); agent (the rest)
- Context: part 1 (D-0150) gives each device a ticket and per-sender keys; something must carry
  audio and video through the SFU with every frame encrypted under those keys, on macOS, iOS,
  Android, Linux and Windows.
- Decision (`apps/calls-media`, its own Cargo workspace so libwebrtc never enters the server's
  build):
  1. **`livekit` =0.12.0** over LiveKit's prebuilt **libwebrtc**, release `webrtc-a545de4`.
     The SDK's build script would download it unverified, so `scripts/fetch-libwebrtc.sh`
     fetches it, checks it against the SHA-256 pinned in `supply-chain/libwebrtc.sha256` (six
     platforms, as GitHub recorded them at upload; macOS also checked by download) and hands it
     to the build as `LK_CUSTOM_WEBRTC`. Apple targets link with `-ObjC`
     (`apps/calls-media/.cargo/config.toml`; every binary linking the crate needs it), or
     libwebrtc's Objective-C codec factories are dropped and the process aborts at start.
  2. **Keys.** A `KeyProvider` per call, never shared-key mode: each identity's key comes from a
     `KeySource` (app-core's `one_to_one_key` or `Messenger::group_call_key`) and is installed
     for this device before connecting, for everyone already in the room on joining, and for
     each newcomer when it connects, before its tracks are subscribed. `install_epoch` puts a new
     epoch's keys in the ring for everyone at once; `send_with` moves this device's senders to
     the new index (the app calls it a second later, §8.2). A (re)published track is put on the
     current index at once (LiveKit starts every sender at 0).
  3. **LiveKit's ratchet is off** (`ratchet_window_size = 0`): keys change only with epochs; a
     ratcheted key is one no epoch secret produced. Frame keys are derived from sender keys with
     LiveKit's default PBKDF2 and salt, so the web app interoperates.
  4. **"Can't decrypt" is reported** (§8.3): with LiveKit's default tolerance (-1) a failing
     frame is dropped silently; with 25 failed frames it reports the participant and marks the
     key invalid. The room then installs the participant's current key again, so a burst of bad
     frames never leaves a good key unused while a wrong key stays reported. Each change of
     state is reported once.
  5. **TLS on aws-lc-rs.** LiveKit's `rustls-tls-webpki-roots` feature turns on rustls's `ring`
     provider; instead the crate takes `__rustls-tls` and asks tokio-tungstenite and reqwest for
     Mozilla's roots directly, compiles rustls with aws-lc-rs only, and installs it as the
     process default before connecting (reqwest without a provider needs one). `ring` and
     `openssl-probe` are no longer in the shipped tree (`ring` remains only in `webrtc-sys-build`,
     a build dependency that downloads nothing when `LK_CUSTOM_WEBRTC` is set). No OpenSSL
     anywhere.
  6. **Media:** the microphone and speaker through WebRTC's platform audio device module;
     camera frames pushed by the app as I420 (VP8, simulcast); remote audio as PCM streams and
     remote video as RGBA frames for the app's canvas (libyuv's `ABGR`, which is the bytes R, G,
     B, A).
- What is not ours to choose: the frame cryptor (AES-GCM) and DTLS-SRTP run on the BoringSSL
  built into libwebrtc, not on aws-lc-rs (aws-lc descends from BoringSSL). Sender keys cross into
  it as a `Vec` LiveKit's API takes by value, which is dropped without being wiped; the key
  schedule's own copies are `Zeroizing`.
- Licences: `zlib-rs` (Zlib), flate2's backend that LiveKit selects, gets a `deny.toml`
  exception; libwebrtc's own `LICENSE.md` (BSD-3-Clause and its third-party notices) goes on
  the app's licences page with it.
- Evidence (`apps/calls-media/tests/media.rs`, against the compose LiveKit with rooms created as
  the `calls` service creates them, keys from `songbird_content::call`):
  - `audio_and_video_cross_encrypted`: B hears A's tone and sees A's grey frames; A's frames
    decrypt.
  - `a_wrong_key_is_never_played`: a participant under another secret is reported as failing
    to decrypt, and nothing of it is heard.
  - `a_new_epoch_locks_out_old_keys`: after a group epoch change, the members who installed it
    still hear the sender at the new index; a removed device that kept the old epoch's keys is
    reported failing and hears nothing.
  - `tls_runs_on_aws_lc_rs` (unit). Clippy with the workspace's lints is clean; `cargo deny`
    passes licences, bans and sources for the crate.
- Consequences: the app's call screens are wired to this crate next (signalling from app-core,
  media from here). Camera capture needs each platform's camera host (desktop through NSH's
  camera, mobile through the native hosts, D-0117); until then a call can be audio-only.

## D-0150 — Calls, part 1: tickets, encrypted signalling and the key schedule

- Date: 2026-11-20
- Status: proposed (waiting for the owner); the media stack is the owner's choice (2026-11-20:
  "LiveKit Rust SDK"), built in part 2
- Decided by: owner (media stack); agent (this part)
- Decision (`songbird_app_core::calls`): tickets from `POST /v1/calls` (presenting the callee's
  access key, so only a contact's call wakes anyone), `/v1/calls/group` and `/v1/calls/join`;
  `Content.call` signals sealed per device with `EXPIRES` 60 s (1:1) or as MLS messages (groups,
  not franked: not visible messages); offers ring no longer than `ring_left_ms` allows; sender
  keys from `songbird_content::call` (1:1: the offer's secret; groups: the MLS exporter at the
  current epoch). No key reaches a server.
- Evidence: `gate_a2::calls_ring_answer_and_agree_on_keys` against the real `calls` service and
  the compose LiveKit: a ticketed room, an offer that rings, an answer with a second identity,
  the same per-sender keys on both sides (and different keys per sender), a hang-up, a group call
  with exporter keys equal on both members (eleven gate tests pass).

## D-0149 — Communities and private channels on the device

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent, under the owner's no-mocks rule
- Decision:
  1. **Channels** (§6.10): a group created with `Policy::CHANNEL`; subscribers join by its
     link read-only; the server refuses their posts (reason 14). The app's "New channel" makes
     one and opens its link page.
  2. **Communities** (§6.9): a community's ID is its announcement group's ID (only admins post
     there), so members need no new content format to know it: a group whose roles let only
     admins send, and which is not a channel, is asked for its community
     (`POST /v1/communities/state`, 404 for a plain group). The community's name is the
     announcement group's title (an encrypted group update); the server's meta blob stays
     unused. Admins of both add a group (`/v1/communities/groups/add`).
  3. **No public directory** (public channels await the owner's legal review, D-0065 §4): the
     seeded directory shows only in the demo fixtures.
  4. The app's bridge gained the handlers four earlier edits had silently missed (a typing
     indicator received, joining a group, group updates, removal), found while wiring this:
     every bridge hook was then checked to exist.
- Evidence: `gate_a2::channels_and_communities` against the real stack: an owner posts in a
  channel a subscriber reads, the subscriber's post is refused, a community's announcement group
  and an added group are listed for a member (ten gate tests pass); `apps/ui` 211 tests.
- Consequences: joining a community's other groups is by their own links (the protocol's
  rule); a community's encrypted info beyond its name, and its picture, come with group info
  (`/v1/groups/meta`, not yet used).

## D-0148 — Group invite links and join requests

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent, under the owner's no-mocks rule
- Decision: links are `https://songbird.chat/g#<base64url(handle ‖ secret)>`
  (`songbird_proto::group_link`); `auth` and the `proof` key come from the secret by HKDF
  (salt `songbird.v1/group-link`). Making a link commits its proof key into the roles, then
  registers `SHA-256(auth)` with the server; revoking withdraws both. Opening a link joins by
  external commit whose authenticated data carries the link proof, or, where joins need
  approval, asks to join; admins list, approve (an ordinary add) and decline requests. Members
  follow an external commit only if it passes the structural rule (D-0078) and carries a valid
  proof under a key the group published, unless it only replaces the joiner's own old leaf. The
  group's context check gained `context_extensions_allowed` (the same rule on extensions a
  client holds). The app's invite page makes or reads the real link, resets it, shares it with
  the system sheet; join requests and pasted group links are real.
- Evidence: `gate_a2::invite_links_and_join_requests` against the real stack: a link joins Bob
  with a proof Alice's device checks, a revoked link opens nothing, an approval link files a
  request Alice lists and approves (nine gate tests pass). The test raises the commit and link
  budgets, which `gate_p05` tests; a real burst of group changes meets 429 (retrying is the
  app's follow-up).

## D-0147 — Groups: removing, leaving, adding later, media

- Date: 2026-11-20
- Status: proposed (waiting for the owner)
- Decided by: agent, under the owner's no-mocks rule
- Decision: removing a person removes every leaf of their devices in one commit (the server
  enforces the roles rule); leaving proposes the device's own `SelfRemove`
  (`POST /v1/groups/propose`) and forgets the group; a member who receives a `SelfRemove`
  stores it and commits it at once (no role needed); a commit that removes this device ends the
  group here; adding people later is the same commit as creating; photos and files in groups are
  uploaded once with `fetches` = the other devices in the group. The app's Exit group, Remove
  and Add members act on real groups.
- Evidence: `gate_a2::group_photos_removals_and_leaving` against the real stack (eight gate
  tests pass).
- Consequences, recorded rather than faked: a device does not learn other members' accounts
  from the MLS tree (credentials are device IDs), so it cannot yet apply the roles rule to
  received commits or judge the delivery service's removal proposals itself; the server applies
  both today. A device-to-account map signed into the group (or carried in the roles extension)
  is the follow-up.

## D-0146 — The group client: create, join, commit and talk over the delivery service

- Date: 2026-11-19
- Status: proposed (waiting for the owner)
- Decided by: agent, under the owner's no-mocks rule
- Decision (`songbird_app_core::mls::client`, on D-0145's provider):
  1. KeyPackages with the capabilities every Songbird leaf has, the device ID as credential,
     single use plus one last resort (`PUT /v1/keypackages`); the private halves saved first.
  2. Creating: epoch 0, the roles extension (this account owner), the delivery service pinned
     from `POST /v1/groups/ds` as the one external sender; `POST /v1/groups`; then one commit
     adding every device of each member, each KeyPackage validated in full and its device on
     the account's verified list (`POST /v1/groups/commit`, merged only on 200).
  3. Group messages: `account ‖ padded Content` in a `PrivateMessage`, shared body, franked.
     The receiver accepts it only if the MLS sender device is on that account's verified list
     (fetched when unknown) and the franking stamp opens.
  4. Receiving: a Welcome joins with the server's tree, only if the group names exactly the
     pinned service key; commits merge only under the same rule; group state saved after each.
  5. Titles travel as `GroupUpdate` data messages (members' devices only).
- Evidence: `gate_a2::a_group_is_created_joined_and_talked_in` against the real `api` (groups
  service, rosters) and `delivery`: the server validates the group and commit, the Welcome
  reaches Bob, the title and messages cross both ways (seven gate tests pass).
- Consequences: not yet: the roles rule on received commits (`songbird_groups::roles::authorize`;
  the server enforces it today), server-proposed removals, removing members and leaving,
  invite links and join requests, external commits for a member's new devices, the stale-epoch
  retry, communities and channels. The app's group screens are next.

## D-0145 — Groups on the device: an OpenMLS provider on aws-lc-rs; the third `unsafe` exception

- Date: 2026-11-19
- Status: accepted (owner, 2026-11-19: "aws-lc-rs provider", over shipping OpenMLS's RustCrypto
  provider with `hpke-rs` (MPL-2.0) and its `crypto-bigint` advisory); the `unsafe` exception
  is proposed, for the owner's review
- Decided by: owner (the provider); agent (its construction)
- Context: groups need a full MLS provider on the device (the server's only verifies). aws-lc-rs
  does not expose seeded ML-KEM key generation (X-Wing derives node keys from path secrets) or
  SHAKE256.
- Decision:
  1. `songbird-aws-lc-ext`: two FFI calls into the aws-lc build aws-lc-rs already links
     (`EVP_PKEY_keygen_deterministic` for ML-KEM-768 from `d ‖ z`; SHAKE256), each object freed
     by a guard, each buffer owned and sized by Rust. `unsafe` is denied in the crate and allowed
     only on its FFI module (as D-0033, D-0118). Tests: SHAKE256 against FIPS 202's empty-input
     vector; seeded keys deterministic, the expanded key embedding its public key.
  2. `songbird_app_core::mls::crypto::DeviceCrypto`: X-Wing (draft-06: SHAKE256 expansion,
     `SHA3-256(ss_M ‖ ss_X ‖ ct_X ‖ pk_X ‖ label)`), HPKE base mode (RFC 9180) with X-Wing's
     HPKE code point `0x647a` in the suite ID, HKDF-SHA256 and AES-128-GCM, the exporter;
     AEAD, HKDF, HMAC, SHA-2 and Ed25519 from aws-lc-rs. Only
     `MLS_128_MLKEM768X25519_AES128GCM_SHA256_Ed25519`.
  3. `DeviceProvider`: that crypto, aws-lc-rs randomness, OpenMLS's in-memory storage (MIT),
     snapshotted into the SQLCipher store.
- Evidence: `tests/groups/tests/device_provider.rs` against OpenMLS's RustCrypto provider
  (libcrux, `x-wing`, `hpke-rs`): identical X-Wing keys from the same path secrets; HPKE
  ciphertexts opened in both directions; equal exporter secrets; a whole group with one member
  on each provider exchanging messages, the aws-lc-rs member's state restored from its snapshot
  in between. The first cross-check failed twice and found the suite-ID code point (OpenMLS's
  `0x004D` is not HPKE's `0x647a`) — the reason the cross-check exists. `cargo deny`: ok.
- Consequences: the group client over `/v1/groups…` (next) uses this provider; the provider and
  the FFI crate join the external audit's scope.

## D-0144 — Block, report and typing through app-core

- Date: 2026-11-19
- Status: proposed (waiting for the owner)
- Decided by: agent, under the owner's no-mocks rule
- Decision:
  1. **Block** (§5.11): `PUT /v1/blocks`; the device keeps its own block list (store schema 4)
     and drops anything a blocked account still sends; the profile key is rotated, the profile
     republished, and the new key shared with every remaining contact as a silent
     `ProfileChanged`, so the blocked account's old access key fails. Unblock:
     `DELETE /v1/blocks` (the primary only). A block of an account never met leaves no fake
     identity: an empty key is "not pinned yet".
  2. **Report** (§5.14): every franked message from another account is kept with its stamp,
     franking key and content exactly as received (`franks`); "Report" sends the newest five
     from that person, each verified by the server; a repeat counts as reported.
  3. **Typing** (§5.7): sealed per device on the ephemeral lane, only to devices with a session
     (typing never starts one); "started" at most every 10 s; shown for 15 s. With "Typing
     indicators" off nothing is sent or shown. Signed `api` requests now cover any request with a
     body, `DELETE` included (unblock carries one).
- Evidence: `gate_a2::typing_reports_and_blocks_work_for_real` against the real stack with the
  production send gate and the reports service (six gate tests pass).

## D-0143 — Reactions, edits and deletes for everyone through app-core

- Date: 2026-11-19
- Status: proposed (waiting for the owner)
- Decided by: agent, under the owner's no-mocks rule
- Decision: reactions, edits and deletes travel as franked `DataMessage` events
  (`Reaction`, `Edit`, `Delete`, PROTOCOL §5.4) through the outbox like messages, but are not
  messages themselves. A reaction is one per reactor and message, the highest counter wins
  (store schema 3, `reactions`); an edit or delete is applied only when its sender is the
  message's author, on both sides (the sender refuses before sending); a deleted message keeps
  its row with no text, content, files or reactions, shown as "deleted". With "Read receipts"
  off, reading a chat marks it read on this device and sends nothing.
- Evidence: `gate_a2::reactions_edits_and_deletes_reach_the_other_side` against the real stack
  (five gate tests pass); `apps/ui` 211 tests.
- Consequences: the 24-hour window for edits and deletes (D-0058) is not yet enforced on
  receipt; edit history is not kept (only the newest text).

## D-0142 — Maps from self-hosted OpenStreetMap vector tiles

- Date: 2026-11-19
- Status: accepted (owner, 2026-11-19: "Self-hosted OSM tiles"), its storage (§1) superseded by
  D-0318; the threat-model row below is proposed, for the owner's approval
- Decided by: owner (the source); agent (the design)
- Context: sharing a location needs a map. Public OSM tile servers forbid app traffic and would
  learn where every user looks; Apple's and Google's map SDKs would too.
- Options considered: OSM's public tiles (policy, privacy), platform maps (Apple and Google see
  every place shown), self-hosted vector tiles (chosen by the owner).
- Decision:
  1. **Data:** OpenStreetMap in the OpenMapTiles schema, built with Planetiler (Europe, z0–14),
     loaded by `tools/maps-import` from an MBTiles file into RustFS as raw MVT objects
     (`maps/v1/z/x/y.mvt`; TMS rows flipped; gzip removed so clients need no inflater). New
     dependency for that tool only: `flate2` with its pure-Rust backend.
  2. **Serving:** `GET /v1/maps/v1/<z>/<x>/<y>` on `api`, unsigned (no account, no device, like
     attachment downloads), on the media serving budget per IP range (kind `t`); 204 for an empty
     tile; publicly cacheable.
  3. **Device:** `songbird_app_core::maps` decodes tiles (bounded: 4 MiB, 20,000 features,
     400,000 points per tile), styles them (water, green, urban, buildings at z14, roads by class,
     rail, rivers, borders, place names) and projects Web Mercator; the app draws them on an NSH
     canvas. A picked place goes inside the end-to-end encrypted message as a `LocationPin`.
     "© OpenStreetMap contributors" shows on every map (ODbL).
  4. **Threat-model row (proposed):** the server sees which map tiles an IP address asks for
     (an area being looked at), never which account; tile requests carry no identifier.
- Consequences: the operator runs Planetiler and the import before maps work (a runbook entry);
  the user's own GPS position needs a native location module (NSH has none), so picking on the
  map comes first; live location stays out of scope (the prompt set).

## D-0141 — A2 app-core, milestone 6 (first part): attachments end to end

- Date: 2026-11-19
- Status: proposed (waiting for the owner)
- Decided by: agent, under the owner's no-mocks rule
- Context: every photo, document and voice note in the app was invented; the server's
  attachment service (Prompt 6) and the format in `crates/content` existed but no client used them.
- Decision: `songbird_app_core::attachments` encrypts with `songbird_content::attachment`
  (AES-256-GCM STREAM, key-committing, Padmé-padded), takes a grant for every recipient device
  plus this account's other devices, uploads in one `PUT` or in parts then `complete`, and puts
  the pointer in the encrypted message; downloads follow the signed URL, verify every chunk, and
  only then confirm `fetched`. `Net` gained `upload` (signed, body not covered, §7.2), `fetch`
  and `fetch_post` (unsigned, §7.3). Held in memory up to 256 MiB per file for now.
- Evidence: `gate_a2::a_photo_goes_encrypted_and_arrives_verified` against RustFS and the real
  `api`: a 300,000-byte photo crosses five chunks, Bob's app-core downloads and verifies it
  byte for byte, and a pointer with a changed digest is refused.
- Then (same day): the app's Photos and Document buttons use the system pickers in real chats;
  photos show from their bytes, files save through the save dialog; received files are kept in
  the SQLCipher store (schema 2, `files`), never as plaintext files on disk. Auto-download
  follows Settings (phones follow the mobile choice: NSH cannot tell Wi-Fi from mobile data);
  "HD uploads" off scales photos to 1,600 px. The gate test reads files through
  `Messenger::file`, and shows the object deleted once its one recipient device confirmed it.
- Consequences: streaming from disk for files above 256 MiB, thumbnails and blurhash, voice
  notes (the microphone needs a native module) and video playback come after.

## D-0140 — Nothing mocked: profiles, photos and username links made real

- Date: 2026-11-19
- Status: proposed (waiting for the owner)
- Decided by: agent, under the owner's rule (2026-11-19): "everything must be implemented. no
  mock allowed or placeholder"
- Context: the app's mocked layer (D-0092) included the seeded demo, fake invite and username
  links, a photo button that only toasted, generated portraits on every avatar, and contacts
  named "Songbird user …" because no one fetched their profiles.
- Decision:
  1. A real account starts empty on the real backend; the demo data serves only screenshot
     fixtures and unit tests (`store::demo`).
  2. Avatars: the system picker (NSH 0.6 `pick_images`, scaled to 640 px), sealed on the device
     under a fresh key (`songbird_app_core::blob`: HKDF to an AES-256-GCM key, a random nonce,
     context `songbird.v1/avatar`), uploaded with `PUT /v1/profile/avatar`, named with its key
     inside the encrypted profile only when the photo's audience is not Nobody. Contacts' profiles
     are fetched with the profile key they shared and opened on the device: real names, about,
     status and photo.
  3. Username links: `https://songbird.chat/u#<base64url(handle [16] || key [32])>`
     (`songbird_proto::username_link`); the username sealed under the link key (same blob
     construction, context `songbird.v1/username-link`); `PUT /v1/username/link` stores only the
     ciphertext. Opening a link passes its handle to the lookup, so a link works when its owner
     is not findable by username (§10.3). Changing the username claims it on the server and
     makes a new link.
  4. Invites use the real invite card (§14.10); sharing uses the system share sheet (NSH
     `share`), copying where a platform has none.
- Consequences: telling contacts a profile changed (`ProfileChanged`, sealed and silent) still
  needs to be sent by app-core; the photo crop is the platform picker's.

## D-0139 — A2 app-core, milestone 4: the app's 1:1 chats on app-core

- Date: 2026-11-19
- Status: proposed (waiting for the owner, with the A2 report)
- Decided by: agent (owner: "Yes, do M4")
- Context: the app's chat screens ran on the mock store (D-0092); the delivery reader counted
  envelopes and never acknowledged them.
- Decision: `apps/ui/src/backend/chat.rs` bridges the UI store and `songbird-app-core`:
  1. With the real backend on and the device registered, app-core opens a SQLCipher file in the
     app's data folder on connect; on its first run it publishes the device's keys, the signed
     device list (the primary, with the account key) and the profile, whose key is the one the
     app's profile code already publishes.
  2. Each delivery is decrypted and stored by app-core, then acknowledged, in `seq` order; one
     it cannot store stays on the server.
  3. Sending in a real chat goes through app-core (no simulated ticks); ticks follow the server's
     answer and the recipient's receipts; reading a real chat sends read receipts. Only text (and
     text with a link) is sent; other kinds fail with a plain message until M5/M6.
  4. New chat → "Message this username on Songbird": the username's hash is looked up and the
     account's identity and devices are checked before the chat opens.
  5. Real accounts and messages get UI IDs from their first 8 bytes with the top bit set, so they
     never collide with the mock's small IDs and need no table on disk.
- Evidence: `cargo build` and `cargo test --lib` (208 tests) in `apps/ui`; the pipeline itself is
  proven by `tests/e2e/tests/gate_a2.rs` (D-0138). Not yet run: two app instances against
  `scripts/dev-app-backend.sh` or the phone test environment (D-0135).
- Consequences: the store key and the device identity seed sit in NSH app storage (marked
  `mock:`) until the Keychain/Keystore modules exist. The mock's seeded chats still show beside
  real ones; a live account should start empty (follow-up). Message times use real minutes
  relative to the UI's "now".

## D-0138 — A2 app-core, milestone 3: the message pipeline; `POST /v1/devices/identity`

- Date: 2026-11-19
- Status: proposed (waiting for the owner, with the A2 report)
- Decided by: agent (owner's request: fill the backend gaps the app needs)
- Context: a client must verify a contact's signed device list (PROTOCOL §4.6) before encrypting
  to their devices, which needs the account identity key that signs it. No endpoint served it:
  the server stored it (registration) but only the account's own devices and recovery used it.
  A backend gap, found while wiring app-core.
- Options considered: put the key inside the device-list answer (changes a format clients
  already parse); learn it in-band from links and QR codes only (a username lookup would then
  give no way to verify a list); a separate endpoint (chosen).
- Evidence: `tests/e2e/tests/gate_a2.rs` against SurrealDB and `valkey-hot`, the real `api` and
  `delivery` with the production send policy (franking key, contact gate): two app-cores with
  their own SQLCipher stores publish keys, signed device lists and profiles; Alice's first
  message goes as a franked request through PQXDH; Bob decrypts, checks the franking stamp,
  stores it, and sends a delivery receipt; a read receipt follows; Bob's reply accepts the request
  and both then send as contacts with each other's access key; six more messages both ways;
  search finds the first over the encrypted store. `cargo clippy -D warnings` clean for
  `songbird-app-core`, `songbird-api` and the test.
- Decision:
  1. `POST /v1/devices/identity` `{"account"}` → `{"identity_key"}`, signed like every device
     request, on the list-fetch budget. The key is public and already on the threat model's list;
     clients pin it on first sight and prove it with a KT lookup (§4.9). A changed key is refused
     (`IdentityChanged`) until the user accepts it.
  2. `songbird_app_core::messenger`: the pipeline behind a `Net` trait (signed `api` requests and
     `Send`), so the app and the tests share it. Sends: sealed content with a franking key, stored
     as `Sending` with its idempotency key in the outbox before any network; the verified device
     list; sessions from fetched bundles whose identity must equal the list's; `ACCESS` with the
     contact's access key, else `REQUEST`; device mismatches refresh the list and retry with the
     same key; retryable rejections stay in the outbox; a `SentTranscript` to the account's own
     devices. Receives: franking stamp split and checked (an unfranked or mismatched visible
     message from another account is dropped), system frames verified with the pinned system
     key (`PrekeysLow` refills, `DeviceListChanged` refreshes), the sender's identity from their
     verified list, everything stored before the caller acknowledges.
  3. Writing to someone shares this account's profile key with them (a request is an invitation
     to talk; a reply accepts theirs, §5.10); receipts and sync messages never carry it.
- Consequences: the app's screens still read the mock store until M4 wires them to app-core.
  KT proofs of the pinned key (`akd_core` verifiers on the device) are not yet checked: TOFU
  until then, with the identity-change warning.

## D-0137 — A2 app-core, milestone 2: the SQLCipher store

- Date: 2026-11-19
- Status: accepted (owner chose SQLCipher, 2026-11-19); the non-Apple `libcrypto` build is to
  be wired in the platform builds
- Decided by: owner (SQLCipher over column sealing); agent (how it is built and keyed)
- Context: A0 asks for SQLCipher; the locked stack names aws-lc-rs; `deny.toml` bans the
  `openssl` crates; OpenMLS already pins `rusqlite 0.37` (one `libsqlite3-sys` per build).
- Options considered: `bundled-sqlcipher-vendored-openssl` (pulls `openssl-sys`, banned);
  `bundled-sqlcipher` with the platform's crypto (chosen); a custom SQLCipher build against
  aws-lc-sys's prefixed symbols (possible later, more build code).
- Evidence: `cargo test -p songbird-app-core` 27 tests, among them: the database file holds no
  plaintext and does not start with SQLite's header; a wrong key is refused (`Locked`); messages
  are stored once per (author, id); status never moves back; receipts from a group take the
  lowest level over the whole audience; device lists never roll back; FTS5 search folds
  diacritics ("buna" finds "Bună") and never parses user input as query syntax. `cargo deny
  check bans licenses`: ok.
- Decision: `rusqlite =0.37.0` with `bundled-sqlcipher` only. Apple: CommonCrypto (the OS's own
  library). Android, Windows, Linux: SQLCipher's OpenSSL provider linked against an AWS-LC
  `libcrypto` built for the target (`OPENSSL_LIB_DIR`/`OPENSSL_INCLUDE_DIR`), so no second
  crypto library ships. A raw 32-byte key (no password KDF), wrapped by the Secure Enclave or
  Android Keystore by the host; `cipher_memory_security`, `secure_delete`, WAL; schema by
  `user_version`. FTS5 lives inside the encrypted file.
- Consequences: the Android, Windows and Linux app builds need the AWS-LC `libcrypto` step (to
  be added to the app's build scripts with the platform hosts).

## D-0136 — A2 app-core, milestone 1: 1:1 sessions implemented from the specifications

- Date: 2026-11-19
- Status: accepted (owner, 2026-11-19, the three questions of `A2-plan.md` §2); the post-quantum
  ratchet step is proposed, for review and formal modelling before release
- Decided by: owner (protocol source, store, execution); agent (the constructions below)
- Context: every app screen exists (D-0092) but app-core (A2) does not, so no message can be
  exchanged. libsignal is AGPL-3.0 (D-0047).
- Options considered: link libsignal (AGPL, audited) versus implement from Signal's published
  specifications on aws-lc-rs (chosen by the owner, as D-0047 for the server). Local store:
  SQLite with column sealing versus SQLCipher (chosen by the owner: whole-file encryption hides
  schema, row counts, sizes and the search index). Post-quantum ratchet: none (PQXDH only, Signal
  2023–2025), Signal's SPQR (erasure-coded ML-KEM braid; complex), or a KEM step on every DH
  ratchet step (chosen; PQ3's idea, simpler than SPQR, ~2.3 KB per message of a chain).
- Evidence: `cargo test -p songbird-app-core`: 21 tests, among them PQXDH agreement with and
  without a one-time key, forged prekey signatures refused, the ratchet's round trips, out of order
  and lost messages, tampering leaving state unchanged, a stripped KEM ciphertext refused, a
  property test over random send schedules and deliveries, simultaneous session starts converging,
  every state surviving its encoding. Prekey uploads are signed by the same XEdDSA code the server
  verifies with. `cargo clippy -D warnings` clean.
- Decision:
  1. **PQXDH** per the specification (X25519, SHA-256, ML-KEM-1024, info
     `Songbird_PQXDH_X25519_SHA-256_ML-KEM-1024`); `AD` also binds `SHA-256(PQPK || CT)`.
  2. **Double Ratchet** per the specification; AES-256-GCM with key and nonce from HKDF of the
     message key; at most 1,000 skipped per step and 2,000 kept.
  3. **Post-quantum step**: each sending chain carries its sender's fresh ML-KEM-768 key and a
     ciphertext to the peer's newest; `KDF_RK(rk, DH || SS)`. Only the initiator's first chain may
     lack a ciphertext (PQXDH covers it); later headers without one are refused.
  4. **Envelope**: the sender's account and device sealed to the recipient device's identity key
     (ephemeral X25519, HKDF, AES-256-GCM), since `Deliver` names no sender. A prekey message's
     identity must equal the one the sender's signed device list names.
  5. **Safety numbers** over account identity keys (Signal's numeric fingerprint, 5,200 SHA-512
     iterations), one number for all devices of both accounts.
- Consequences: an external audit and a formal model of 3 and 4 before public launch. M2 (the
  SQLCipher store) brings OpenSSL inside SQLCipher only, recorded then.

## D-0135 — A phone test environment on one Coolify server; TLS to delivery in the app

- Date: 2026-11-19
- Status: proposed (waiting for the owner)
- Decided by: agent (owner's request: "deploy the whole app including the needed services on my
  VPS to test the app on my iPhone", LiveKit included)
- Context: the owner's existing Hetzner server (x86, 8 cores, 15 GB) already runs Coolify, whose
  Traefik owns 80/443, and other services. `deploy/bin/env-up` builds new servers with OpenTofu and
  needs SOPS secrets that do not exist yet, so it does not fit. The app had never reached a running
  server (D-0092) and only spoke plain TCP to delivery.
- Options considered: the `beta` pipeline on new servers; a Coolify-managed compose resource built
  from GitHub (needs Coolify's GitHub app, builds Rust on the server through Coolify); a compose stack
  deployed over SSH and routed by Coolify's Traefik through its file provider (chosen). For
  delivery: TLS terminated by Traefik (breaks D-0018: the device signs the TLS exporter, which would
  be Traefik's) versus SNI passthrough with delivery's own certificate (chosen). For the app's TLS:
  a second setup with the operating system's verifier (tried first, then dropped) versus
  `songbird_client::web_tls()`, which the proxy route (Prompt 9) already uses (chosen: one TLS setup,
  no new dependency).
- Evidence (2026-11-19, from outside the server):
  - `api.songbird.chat` 200 over HTTP/1.1 and HTTP/2; `livekit.` 200; TURN/TLS on 5349 and LiveKit
    TCP 7881 reachable; Let's Encrypt certificates valid.
  - `ws.songbird.chat:443`: `101 Switching Protocols`, `songbird.v1`, served by delivery (TLS 1.3,
    ALPN `http/1.1`). Before the fix below Traefik answered `418` from `noop@internal`.
  - The owner's iPhone registered (`songbird_api_registrations_total 1`, `handles_claimed_total 1`)
    and authenticated to delivery over TLS (`songbird_delivery_auth_ok_total 1`, no failures).
  - With `web_tls()` on `main` (Prompts 8–11 merged): a second device (the iOS simulator) registered
    and connected ("Connected. Signed in with this device's key"; `registrations_total 2`).
  - App: `cargo test --lib` 206 passed, including `plain_tcp_only_to_this_machine`.
- Decision:
  1. `deploy/dev-vps/`: compose project `songbird` (SurrealDB, valkey-hot, valkey-jobs, RustFS, api,
     delivery, calls, LiveKit), images built on the server from the checkout, `environment = "dev"`,
     services as 65532 with read-only roots and no capabilities. Secrets are generated on the server
     into `/opt/songbird/secrets` (0640 root:65532) and never leave it. The stores publish no ports.
  2. Traefik routes in `/data/coolify/proxy/dynamic/songbird.yaml`: api and LiveKit terminated by
     Traefik; `ws.` passed through by SNI to delivery. No HTTP router may match `ws.`: one did (to
     obtain the certificate) and Traefik served it instead of the passthrough. Certificates for `ws.`
     and `turn.` come from a router on `turn.` with a `domains` list, and `certs.py` exports them
     daily (restarting delivery or LiveKit on change). Songbird's routers keep no access log
     (invariant 6).
  3. LiveKit single node without its Valkey; TURN/TLS on 5349 (443 belongs to Traefik); the deny set
     of D-0091 kept. Hetzner firewall: TCP 7881, UDP 7882, TCP 5349, UDP 3478 added.
  4. App: TLS 1.3 (`songbird_client::web_tls()`: aws-lc-rs, Mozilla's roots) to any delivery address
     that is not loopback; plain TCP only to loopback; the proxy route keeps its own. No new
     dependency. `SONGBIRD_SERVER=<domain>` at build time sets the default addresses (billing at
     `billing.<domain>`, not deployed here).
  5. App fix: `backend::run` and the delivery task now run under a detached owner. Register first
     saves the address, which re-renders its view and disposed the owner the task was made under; NSH
     cancels such a task before its first poll, so registration silently never ran.
- Consequences: not `beta`: no mTLS, no worker (account deletion is queued, not carried out), the
  mailbox in memory, push off, IP throttles see Traefik's address. iOS builds need
  `IPHONEOS_DEPLOYMENT_TARGET=17.0` (Rust's default iOS 10 lacks `___chkstk_darwin`, which aws-lc
  needs); to be set in the app's build. Revisit: replace with `beta` once secrets exist; the shared
  host also runs unrelated services and exposes Postgres (5432) and Coolify (8000–8080) to the
  internet, which the owner should restrict.

## D-0134 — Prompt 11, the security review's fixes

- Date: 2026-11-19
- Status: accepted; the threat-model rows approved by the owner on 2026-11-19
- Decided by: agent, after an independent read-only review of the whole Prompt 11 diff
- Context: `docs/reports/P11-gate.md` (the review and what was done about each finding).
- Decision:
  - **Mollie**: each payment counts once (its ID remembered 400 days); the period runs from its
    `paidAt`; only the first payment turns renewal on; a revoked row takes no new checkout
    (409 `revoked`; the app starts over with a new secret).
  - **No clock linkage**: billing's `at` and the registry's `ent.at` are whole days; a provider
    API answer keeps the row's stamp; a transaction presented by the app counts by its day.
    Kept tokens are redeemed at a random moment of their month's first two days; vault day
    passes are fetched up to a week ahead at start-up, never by a backup run.
  - **Trust in keys**: the app trusts only token keys and a support key shipped with the build;
    a development build without them pins the first seen and refuses any other ID; a release
    build without them refuses plans and support. Backups use the same pin.
  - **Abuse signals**: a reporter counts once per sender (keyed pair mark, 31 days); a block
    consumes the request mark it counts.
  - **Budgets**: `/v1/invites/status` 60 an hour per account; Google's keys refetched for an
    unknown key at most once a minute; billing's range budget keys IPv6 on the whole /48 and
    evicts only idle ranges (new ranges wait when the table is full of busy ones).
  - **Staff**: `support open` and `reply` need `--confirm` and are audit-logged; tickets are
    looked up by ID. The app treats only 409 `spent` as already redeemed.
- Consequences: a release must ship the deployment's token and support public keys in the app
  (a gate item for Prompt 13's release). Not changed: the app's secrets in plain app storage
  (the development stand-in for the Keychain / Keystore, like the identity seed); a first
  purchase's tokens are redeemed at once (the user is waiting), seen only by an observer of both
  services' live traffic.

## D-0133 — Prompt 11, milestone 7: the app on real plans

- Date: 2026-11-19
- Status: accepted by the agent within D-0126 (M7)
- Decided by: agent, within the owner's plan
- Context: `docs/reports/P11-M7.md`.
- Decision:
  - The app pins the token key on first sight (per key ID, kept in app storage) and refuses a
    different key under the same ID; tokens that fail their proof are refused.
  - Desktop purchases go through Mollie in the browser with a subscriber secret kept on the
    device; the app polls billing (5 s, at most 15 minutes) and then redeems this month's token;
    next month's is kept and redeemed in its month.
  - A support ticket names the account only when the user turns on "About my account" (and for
    appeals); logs only with consent, exactly the previewed scrubbed text.
  - Limited and suspended accounts see a banner and a status page with the appeal; the
    entitlement answer carries the standing.
  - Family seats' links are shared by the owner by hand (copy), never sent by Songbird.
- Consequences: StoreKit 2 and Play Billing wait for the native hosts; the live purchase run waits
  for a Mollie test account or a locally served emulator.

## D-0132 — Prompt 11, milestone 6: support, legal requests and invites without a data sink

- Date: 2026-11-19
- Status: accepted by the agent within D-0126 §9–§12; the threat-model rows (§1, §3.28, §6)
  approved by the owner on 2026-11-19; the legal process awaits counsel
- Decided by: agent, within the owner's plan
- Context: `docs/reports/P11-M6.md`.
- Decision:
  - **Support tickets** in the registry (`ticket`, `ticket_msg`): opened signed (the account
    attached; priority on Plus; required for appeals) or unsigned (anonymous); every message
    sealed on the device to the support key (`Domain::Support`) or by staff to the ticket's own
    reply key (`Domain::SupportReply`); a random ID and a bearer drawn by the server, the bearer
    stored hashed; one 404 for a wrong bearer and no ticket; 50 messages of 32 KiB at most;
    budgets per keyed IP range; deleted at close with every message, 90 days untouched at most;
    unlinked when the account is deleted; listed (never their contents) in the account's export,
    as is its standing. `songbird-admin support keygen | list | open | reply | close`.
  - **Legal requests**: `songbird-admin legal export` is the account's GDPR export wrapped with
    the case and a scope statement, written to a new 0600 file, audit-logged and counted;
    `legal record` counts the rest; `transparency` prints a half-year's Markdown report from
    counts only (`legal` table) and the standings now. `docs/RUNBOOKS/legal-requests.md`.
  - **Invites**: `POST /v1/invites/status` (signed, up to 50 code hashes, live or not); the
    invite link (`crates/proto/src/invite_link.rs`): everything in the fragment, versioned,
    parsed strictly.
  - The support throttle key is derived (HKDF, `songbird.v1/support-throttle`) from the push
    index secret every `api` node already shares, rather than a new secret to provision.
- Options considered: tickets in an external helpdesk (rejected: a third party holding users'
  accounts and logs); a ticket bearer chosen by the client (rejected: the server cannot vouch for
  its entropy); a per-inviter "invites used" counter (rejected, D-0038).
- Evidence: `crates/accounts/tests/support_live.rs` (4), `services/api/tests/plans_live.rs`
  (`support_tickets_are_sealed…`, `an_inviter_sees_only…`), `crates/proto` `invite_link` tests
  (RFC 4648 vectors) and fuzz target `invite_link`, `tools/admin` `support` and `legal` tests.
- Consequences: staff must keep retired support keys until their tickets close; the M7 app adds
  the Help form (consent and preview of logs), the appeal screen and the invite link.

## D-0131 — Prompt 11, milestone 5: abuse controls without content

- Date: 2026-11-19
- Status: accepted by the agent within D-0126 §7–§8; the threat-model rows (§1, §3.28, §4) approved by the owner on 2026-11-19
- Decided by: agent, within the owner's plan
- Context: `docs/reports/P11-M5.md`.
- Decision:
  - Escalating proof of work: +1 bit at 3, 10 and 30 registrations from a range in the hour,
    +1 at 300 across the deployment and +2 at 1,200, at most +4.
  - Standings `limited` (automatic, 7 days from the latest signal) and `suspended` (moderators
    only), in the registry and the entitlements snapshot, followed by `api` and delivery.
  - New accounts (30 days): 5 requests an hour, burst 10; limited: 1, burst 2, and no new group
    links; suspended: every send rejected with reason 15 `Suspended`, no sender certificate, no
    new calls; receiving, export, deletion and appeals always work.
  - Signals under keyed tags, evaluated on arrival: five distinct reported direct messages in 30
    days; five blocks in 7 days by people the account sent a request to, at least 20 % of its
    requests. Group reports never limit automatically.
  - `songbird-admin moderation decide | lift | show`, audited; a decision deletes its report.
- Evidence: `tests/e2e/tests/gate_p11.rs` (3), `registration_live::a_registration_flood…`,
  `crates/entitlements` tests, `tools/admin` tests.
- Consequences: a new wire reject code (15), read by older clients as unknown. M6 adds appeals
  through support.

## D-0130 — Prompt 11, milestone 4: Family seats without a family graph; the vault unlinked

- Date: 2026-11-19
- Status: accepted by the agent within D-0126 §5 and §6 (re-deciding D-0119 §3); the
  threat-model rows (§1, §3.27, §3.28) approved by the owner on 2026-11-19
- Decided by: agent, within the owner's plan
- Context: `docs/reports/P11-M4.md`.
- Decision:
  - **Family:** a mailbox in `api` of random families and up to five slots, managed by the hash
    of the owner's management token, each slot read by the hash of its member's bearer, holding
    a token sealed (ChaCha20-Poly1305) under a key from the invite link the server never sees.
    No account anywhere; removal at once (the month redeemed stays); a family 60 days unused
    goes.
  - **Vault:** no owner. `POST /v1/vault/tokens` issues day passes (a week ahead, the account's
    level) and creation tokens (two per 180 days per account) to the primary, blinded; a vault
    is created with a creation token and written under a day pass presented once a day; its
    quota is the pass's level; it keeps the day of its latest pass and last use and is retired
    after 365 days unused. `vault_owner` is removed. Deleting an account does not reach the
    vault (the app deletes it first).
  - The vault adapter takes `Passes` instead of a device signer; the app's `AppPasses` pins the
    token key per process (release builds ship it).
- Evidence: `services/api/tests/plans_live.rs::a_family_shares_plus_without_naming_anyone`,
  `crates/tokens/src/family.rs` tests, `tests/e2e/tests/gate_p10.rs` (8 of 8).
- Consequences: Prompt 10's PROTOCOL §11.8 and threat-model rows change (owner gone, passes
  added); M7 builds the app's Family screens on the mailbox.

## D-0129 — Prompt 11, milestone 3: billing, a service of its own

- Date: 2026-11-19
- Status: accepted by the agent within D-0126 §1–§4; the threat-model rows (§1, §3.28, §6) approved by the owner on 2026-11-19; the sandbox runs wait for the owner's accounts (D-0126 §11)
- Decided by: agent, within the owner's plan
- Context: `docs/reports/P11-M3.md`.
- Decision:
  - `services/billing`: its own database and credential, its own uid (`billing_uid`), the only
    holder of the providers' credentials and, with `api`, of the token secret; no registry
    access; no account anywhere.
  - Rows under `HMAC(billing secret, provider ‖ ID)`; Apple's and Google's IDs never stored;
    Mollie's customer and subscription IDs stored (needed to cancel); lapsed rows deleted 400
    days after the last paid day.
  - Apple: `x5c` exactly leaf, intermediate, pinned root (Apple Root CA - G3, its SHA-256 checked
    at start in production); Apple's marker extensions on leaf and intermediate; rustls-webpki
    for the path; `ES256`; bundle, environment, type and no `appAccountToken`; the App Store
    Server API as the source of truth when configured.
  - Google: the Play API as the only source of state; Google's OIDC token on every notification;
    test purchases refused in production; `obfuscatedExternalAccountId` refused; voided
    purchases revoke for good; pending purchases acknowledged.
  - Mollie: customers with no name or e-mail; webhooks fetched back; one subscription per row;
    paid through the next charge plus 7 days; refunds and chargebacks revoke.
  - Replays skipped by message ID; older states ignored; caps spent atomically (retried on write
    conflicts); a per-node budget per IP range for unauthenticated requests.
  - **New direct dependency:** `rustls-webpki` 0.103.16 (already in the tree under rustls,
    vetted), for certificates from the network; `rcgen` (in the workspace) as a dev-dependency
    for the test PKI.
- Evidence: `services/billing/tests/billing_live.rs` (7 live tests), unit tests (13), fuzz
  `billing_inputs`.
- Consequences: M4 adds Family seats and vault tokens on billing's and `api`'s tokens. The
  gate's sandbox item needs the owner's App Store Connect, Play Console and Mollie test accounts.

## D-0128 — Prompt 11, milestone 2: anonymous tokens on RFC 9497's POPRF

- Date: 2026-11-19
- Status: accepted by the agent within D-0126 §2; the threat-model rows (§1, §3.28, §6) approved by the owner on 2026-11-19
- Decided by: agent, within the owner's plan
- Context: D-0126 §2 chose anonymous tokens so billing and accounts share no identifier, and
  asked for the evaluation of libsignal's credential library. `docs/reports/P11-M2.md`.
- Options considered: libsignal `zkcredential` (AGPL, a port; hidden attributes not needed for
  payments); a VOPRF key per level and month (the plan's first idea: many keys to publish and
  pin, each a chance to tag a user); RFC 9497's POPRF with the metadata as public input; plain
  linkage in a stricter store (refused by the owner's plan).
- Decision:
  - `crates/tokens`: RFC 9497 `ristretto255-SHA512`, all three modes, written from the RFC on
    `curve25519-dalek` 5 and aws-lc-rs, checked against all of Appendix A.1. No new external
    dependency.
  - Tokens on the POPRF: metadata `"songbird.v1/token\0" || kind || level || period`; key ID
    `n` = `DeriveKeyPair(secret, "songbird.v1/token-key\0" || n)`; the highest ID issues,
    every listed ID redeems; apps pin the public keys; the client checks the batched DLEQ proof
    against the pinned key before unblinding; nullifier `SHA-256(context || key || info ||
    nonce)`.
  - Plan tokens: one a month per level, redeemable in their month and the one before, Plus
    through the month's end plus 3 days; nullifier and entitlement in one transaction.
  - `[api.tokens]` (the secret shared with billing only), `POST /v1/entitlements/redeem`
    (30 an hour per account), `GET /v1/tokens/keys`.
  - Songbird's vector re-derived in CI by `vectors/check.py` (Python standard library,
    ristretto255 from RFC 9496).
- Evidence: `crates/tokens/tests/rfc9497.rs`; `src/token/tests.rs` (9); `vectors/check.py`;
  `services/api/tests/plans_live.rs` (3); fuzz `tokens` (6.6 million runs); `tests/bench.rs`.
- Consequences: M3's billing issues plan tokens under its caps; M4 adds vault tokens (kinds 2
  and 3). Key transparency for the token keys is proposed for Prompt 12.

## D-0127 — Prompt 11, milestone 1: entitlements, one snapshot, every limit by plan

- Date: 2026-11-19
- Status: accepted by the agent within D-0126; the threat-model rows (§1, §3.28, §4) approved by the owner on 2026-11-19
- Decided by: agent, within the owner's plan
- Context: `docs/reports/P11-M1.md`.
- Decision:
  - `crates/entitlements`: levels (Free 0, Plus 1; every Family seat is Plus), a catalogue
    from `[api.plans]` with the owner's numbers by default (D-0126 §3), refused at start-up if
    a higher level allows less or a number is out of bounds; a snapshot of the accounts not on
    Free, swapped whole (`arc-swap`) when `entver` changes; expiry by date at every reader.
  - Registry `ent:[account]` (level, last UTC day, source `grant` or `token`) and `entver`;
    deleted with the account; in the GDPR export. Teams tables `org`, `org_admin`,
    `org_member`, `org_device` defined and empty.
  - `api` enforces every limit from the account's level: device links, the largest file (413
    `plan`), upload bytes a day, new packs per 30 days (429 `plan`), the vault's space and
    chunks (its owner's plan). Downgrades refuse additions and delete nothing.
  - The former configuration numbers stay as the deployment's ceilings, with defaults raised so
    the plans decide. Budgets of bytes and packs have a record per level.
  - `GET /v1/entitlements`; `songbird-admin plans grant | revoke | show`, audit-logged with the
    account (an operator's change to one account must be attributable).
  - No new external dependency (`arc-swap`, `serde`, `tokio` are in the workspace).
- Evidence: `crates/entitlements` tests (8, two of them property tests);
  `crates/accounts/tests/entitlements_live.rs`; `devices_live::the_plan_sets_the_device_limit…`;
  `media_live::the_plan_sets_file_size_daily_bytes_and_packs`;
  `gate_p10::the_quota_is_the_owners_plan_and_a_downgrade_keeps_the_backup`.
- Consequences: M2 redeems anonymous tokens into `ent` (`extend_entitlement`). `delivery`
  follows the snapshot from M5 (standings). PROTOCOL §14 is appended after §13.

## D-0126 — Prompt 11: the plan, and the owner's decisions it needs

- Date: 2026-11-19
- Status: accepted (owner, 2026-11-19, "Approve all": every recommendation)
- Decided by: owner, on the agent's plan `docs/reports/P11-plan.md`
- Context: Prompt 11 asks for Free, Plus, Family and (later) Teams plans enforced everywhere,
  payments verified server-side with minimal linkage to accounts, and abuse controlled without
  reading content. What exists: limits scattered in configuration (devices, vault, file size,
  uploads), GCRA budgets almost everywhere, fixed-difficulty proof of work, franked reports
  sealed to an offline key, `songbird-admin` with its audit log, the GDPR export, mocked plan,
  help and invite screens. Missing: a catalogue and snapshot, any payment verification, a
  credential scheme, families, standings, moderation decisions, legal tooling, support. libsignal's
  `zkcredential` is AGPL-3.0-only and never linked (D-0047).
- Options considered and evidence: in the plan ("What Prompt 11 starts from", "Findings").
  The credential evaluation the prompt asks for: `zkcredential` (port, as D-0049 did for
  usernames) against Privacy Pass on the RFC 9497 VOPRF (key per level and month) against plain
  linkage in a stricter store. Recommended: the VOPRF, which gives payments the same
  unlinkability with far less cryptography to own; hidden attributes are not needed.
- Decisions asked of the owner (recommendations first):
  1. the milestones as written, with a separate `billing` service and database;
  2. anonymous monthly tokens between billing and accounts, no shared identifier;
  3. the plans and limits table (Plus 10 devices, 4 GiB files, 50 GiB uploads a day and backup
     space, 50 packs a month; prices as the app's mock);
  4. Mollie as the EU provider (Songbird the merchant of record, VAT through OSS);
  5. unlinked Family seats through a family mailbox, removal at the month's end;
  6. the vault unlinked from the account on daily tokens, deleted after 12 months unwritten;
  7. automatic actions only limit outreach; suspension by moderators; a keyed counter of
     verified reports per reported account added to THREAT_MODEL §1;
  8. a suspended account receives, exports, deletes and appeals, but cannot send or call;
  9. sealed support tickets, the account only when attached, logs only with consent;
  10. the legal export tool, a counts-only register, a transparency report twice a year;
  11. the owner's App Store Connect, Google Play and EU provider test accounts for the sandbox
      item; counsel on VAT records and the legal process;
  12. Teams as reserved, empty tables;
  13. the app's M7, StoreKit 2 and Play Billing with the native hosts later.
- Agent decisions, unless the owner objects: in the plan's question 14.
- Consequences: M1 (entitlements) is next.

## D-0125 — Prompt 10: the security review's fixes

- Date: 2026-11-19
- Status: accepted by the agent within D-0119; the threat-model rows (§3.27, "review") await
  the owner
- Decided by: agent, within the owner's plan
- Context: an independent, read-only review of the whole Prompt 10 diff (by a separate agent
  given the code, not this session's conclusions) found no critical issue (the format's
  cryptography, the Noise handshake against revision 34, the vault's authorization and the token
  kinds held) and these problems, each fixed with a test:
  1. **Medium–high: the transfer's six digits could be ground.** A man in the middle who knew the
     code (filmed, or copied with "Copy code") could finish a handshake with the new phone, then
     try responder keys against the old phone until its digits matched (about 2^20 tries); and the
     new phone applied what it received without its user's confirmation.
  2. **Medium: the vault quota could be exceeded** by two uploads racing for one name (one counted
     small, the other stored large), or by an upload landing after its chunk was forgotten.
  3. **Medium: objects written after a vault was turned off survived it** (an upload between
     reservation and store, or after the worker's last listing), and a stale manifest swap could
     land in a re-created vault.
  4. **Medium: strangers could block a primary's hand-over and linking** (one shared per-account
     throttle; recovery tokens counted towards the device limit), and the recovery endpoint told
     whether an account exists.
  5. Low: a connection that sent one byte stalled the transfer listener forever.
  6. Low: a malicious store could make a restore keep huge objects (64 MiB each, or 4 GiB archive
     entries) before any size check.
  7. Low: two backup runs on one device could leave a backup naming a chunk the other collected.
  8. Low: WebDAV took `http://`, sending the app password in clear.
  9. Info: rollback and fork were judged on the unauthenticated header; the transfer's record
     limit (9 MiB) was below the largest manifest; the recovery key alone taking over an account
     without a PIN deserved saying in the app; OAuth `state` is not checked yet (nothing calls
     the OAuth flow yet: checked when the redirect handler is wired, Prompt 10 follow-up).
- Options considered (1): a longer code (more digits to compare, still grindable in principle);
  SAS with a commitment (ZRTP, Bluetooth numeric comparison); removing "Copy code". Chosen: the
  commitment, the new phone's own confirmation, and keeping "Copy code" (desktops have no
  camera), now harmless on its own: the code gives one attempt at 10⁻⁶.
- Options considered (4): cap outstanding recovery tokens per account, replacing older ones.
  Rejected: a stranger could then cancel a recovery in progress; since recovery tokens no
  longer count towards the device limit, the per-account throttle (20 an hour) bounds them.
- Decision:
  1. The new phone sends `SHA-256("songbird.v1/transfer-commit\0" || e_pub)` before the first
     message; the old phone refuses a reply with another key. The vector gains the commitment
     (the Noise messages are unchanged) and `transfer_check.py` re-derives it. The new phone asks
     "Does your old phone show this code?" and answers `OK`, recovers and applies only after
     "They match"; "They don't match" ends it with nothing changed.
  2. A chunk's reservation returns the size recorded for an existing name; another size is 409
     `size`. After storing, the upload checks its chunk is still recorded in the same epoch, and
     deletes its object if not.
  3. Reservation and manifest swap check the vault's epoch inside their transactions (gone
     otherwise). `vault_gone` rows carry their time; the worker deletes the prefix at every sweep
     and forgets the row only after `VAULT_GRACE` (15 minutes).
  4. Hand-overs throttle per primary (`ht`), recovery tokens per account (`rt`); the device limit
     counts only link tokens; an unknown or deleting account gets a token that is never stored.
  5. `accept` runs up to eight handshakes at once, each with 20 seconds; the old phone's
     handshake has the same timeout.
  6. A restore refuses an object larger than `max_chunk_object()` before staging it; archive
     index entries are bounded the same way.
  7. Backup runs to one kind of store take turns in a process; before the swap, every chunk the
     run reused from the listing is checked to be still there.
  8. WebDAV and S3 take `http://` only to the device itself (`localhost`, loopback).
  9. `open_manifest` checks the tag before judging rollback and fork; the transfer's record limit
     is the largest chunk or manifest object; the app says where it shows the key that it can
     move the account, and the Settings help says the key without a PIN is a takeover.
- Evidence: `a_reply_must_carry_the_key_committed_to_before_the_first_message`,
  `a_connection_that_stalls_does_not_hold_up_the_old_phone`, the vector and `transfer_check.py`;
  `Screens_backups.test.tsx` (the new phone waits for its own "They match");
  `a_name_keeps_its_size_and_late_uploads_leave_nothing`, the extended
  `turning_backups_off_and_deleting_the_account_leave_nothing`;
  `strangers_asking_for_recovery_tokens_block_neither_hand_over_nor_linking`;
  `an_oversized_object_is_refused_before_it_is_kept`,
  `runs_at_once_never_leave_a_backup_naming_missing_chunks`;
  `a_password_never_goes_over_plain_http_to_another_computer`,
  `plain_http_only_to_this_computer`; the garbage-manifest case in
  `a_store_cannot_roll_back_or_fork_a_device_that_has_seen_a_backup`.
- Consequences: the transfer protocol gains one message (PROTOCOL §11.9); the vault answers 409
  `size` (§11.8); the hand-over flow on the new phone has one more tap. Still open and stated:
  the recovery secret and credentials sit in NSH app storage until app-core's keychain (A0);
  the OAuth `state` check comes with the redirect handler.

## D-0124 — Prompt 10, milestone 5: the app's backups, restore and transfer

- Date: 2026-11-19
- Status: accepted by the agent within D-0119; the threat-model rows await the owner
- Decided by: agent, within the owner's plan
- Context: `docs/reports/P10-M5.md`.
- Decision:
  - The recovery key is real (D-0119 §2), made once and kept on the device; the onboarding
    shows 16 groups; restore checks the key's own check before fetching.
  - Backups go to the vault, an encrypted folder (the user's Documents in release builds, the
    app's data folder in debug builds), S3 and Nextcloud; the three OAuth clouds and iCloud say
    "Coming soon" (D-0119 §6).
  - Restore tries the chosen place, then the Songbird server, then this device's folder;
    applies only a fully verified backup; recovers the account when the device has none.
  - The transfer compares six digits on the old phone before sending; the new phone verifies
    the whole backup before saying yes and recovers with the hand-over.
  - Debug builds only: mod+alt+b on the restore screen backs this device up and fills in its
    key, for review and screenshots.
- Evidence: `apps/ui/src/backend/backup.rs` tests; `apps/ui/Screens_backups.test.tsx` (9 tests,
  headless and macOS); the app's 201 tests.
- Consequences: M6 is the gate.

## D-0123 — Prompt 10, milestone 4: account recovery, the transfer, and messages by time

- Date: 2026-11-19
- Status: accepted by the agent within D-0119 (§1, §4, §10); the threat-model rows await the
  owner
- Decided by: agent, within the owner's plan
- Context: `docs/reports/P10-M4.md`.
- Decision:
  - Account recovery (PROTOCOL §4.11) on the link request: a recovery token (unsigned,
    throttled) or a hand-over token (the primary's), the account identity key's signature over
    the link transcript under `"songbird.v1/recover-account\0"`, the PIN or a passkey for a
    recovery token; one transaction disables every old device and creates the new primary.
    Tokens carry their kind (`ltoken.kind`).
  - The transfer (§11.9): Noise `NNpsk0_25519_ChaChaPoly_SHA256` written on aws-lc-rs (no Noise
    library), the QR payload as prologue, a 6-digit comparison code, the backup format under a
    one-time key, `OK` only after the new phone verified everything.
  - **Records ordered by time across chats** (§11.5): the measurement showed chat-by-chat order
    re-uploads the whole messages stream for one message in every chat (158 MB a day on the
    large history); by time it is 1.5 to 3.7 MB. v1's vectors were regenerated (unpublished).
- Evidence: `services/api/tests/devices_live.rs` (three recovery tests, the existing eight
  unchanged); `crates/backup-storage/tests/{transfer,platforms,cost}.rs`; `gate_p10`'s
  `incremental_cost_on_the_vault`; `transfer_check.py`.
- Consequences: M5 wires recovery, restore and the transfer into the app.

## D-0122 — Prompt 10, milestone 3: the third-party stores; `WebDAV` and Drive without an atomic swap

- Date: 2026-11-19
- Status: accepted by the agent within D-0119 (§6, §7); the threat-model rows await the owner
- Decided by: agent, within the owner's plan
- Context: `docs/reports/P10-M3.md`.
- Decision:
  - Adapters for S3, `WebDAV`, Google Drive, OneDrive and Dropbox in `crates/backup-storage`,
    each on the device, over the `Http` trait; OAuth with PKCE (RFC 8252, RFC 7636), public
    client IDs, refresh once on a 401; the iCloud interface as `ICloudBridge` with its contract
    and a reference bridge that passes the suite.
  - `BackupStore::atomic_swap`: `false` for `WebDAV` (the suite showed Apache `mod_dav`'s
    `If-Match` and even its exclusive `LOCK` let racers through) and Google Drive (no
    conditional write); the run reads the manifest back after a swap; overtaken devices see a
    fork. The owner's alternative, if this is not acceptable: drop `WebDAV` and Drive, or warn
    in the app when a second primary appears.
  - Apache `httpd:2.4.66` (Debian, by digest `sha256:89a0b59e…cbea`) with `mod_dav` in compose
    for CI (Alpine's has no DBM driver); `WEBDAV_PASSWORD` in `.env`.
  - Emulators for Drive, OneDrive and Dropbox written from the documented APIs; the real
    providers are checked once the owner registers the OAuth apps.
- Evidence: `crates/backup-storage/tests/{clouds,adapters_live,conformance}.rs`; a manual run
  on Nextcloud 31.0.14.
- Consequences: M4 builds account recovery and the transfer on these stores.

## D-0121 — Prompt 10, milestone 2: one store interface, a conformance suite, the Songbird vault

- Date: 2026-11-19
- Status: accepted by the agent within D-0119; the threat-model rows await the owner
- Decided by: agent, within the owner's plan
- Context: `docs/reports/P10-M2.md`.
- Decision:
  - `crates/backup-storage`: `BackupStore` (async, `async-trait`, already a workspace
    dependency) with memory, folder, archive-file and vault adapters; the runs (`run`) and the
    conformance suite (`conformance`). HTTP behind an `Http` trait; `HyperHttp` on hyper and
    rustls (both already in the tree).
  - The vault in `api` (PROTOCOL §11.8): reads by the two headers alone; writes also signed by
    the owning account's primary; rows and objects keyed by `HMAC(server key, vault ID)`;
    a random epoch per vault incarnation in the object prefix; turning off deletes the rows at
    once and leaves `vault_gone` for the worker; one 404 for every miss, counted per range;
    quotas from `[api.vault]` (5 GiB, 100,000 chunks, two vaults per account, D-0119); shapes
    checked before counting; chunks recorded before storing; manifest objects under random
    names, swapped in one transaction, the loser's deleted.
  - Worker: vaults go with their account and when turned off, every object deleted and the
    prefix listed empty.
  - Chunks are buffered in `api` (≤ 8.25 MiB) for the signed body check.
- Evidence: `crates/backup-storage/tests/conformance.rs`; `tests/e2e/tests/gate_p10.rs` (six
  live tests); p50/p99 in the report; fuzz `backup_format`.
- Consequences: M3 adds S3, WebDAV, Google Drive, OneDrive and Dropbox on the same trait and
  suite.

## D-0120 — Prompt 10, milestone 1: the backup format

- Date: 2026-11-19
- Status: accepted by the agent within D-0119 (the owner's plan); the threat-model rows await
  the owner
- Decided by: agent, within the owner's plan
- Context: Prompt 10 asks for a versioned, chunked, encrypted, incremental, verified backup
  format readable on every platform, with byte-exact vectors and a cross-platform determinism
  test. `docs/reports/P10-M1.md`.
- Decision:
  - `crates/backup-format` (PROTOCOL §11.1–11.7): the 64-character recovery key with a 64-bit
    check; HKDF-SHA256 keys (vault ID, vault access, manifest, chunk, chunk name, chunker);
    XChaCha20-Poly1305 chunks and manifests with Padmé padding, the name or the vault ID in the
    AAD; chunk names by HMAC-SHA256 of the plaintext; the manifest's generation in the clear and
    authenticated, the previous manifest's hash inside.
  - Three stream kinds instead of a section per content type: one records stream in a
    canonical order (so the chunker resynchronises after an edit and small chats share chunks),
    one small-media stream of blobs under 1 MiB, and one stream per larger media file; each file
    stored once.
  - The keyed `FastCDC` chunker at 1/2/8 MiB (3.7 GB/s, 2.35 MiB average on an Apple M5 Pro).
  - A two-phase reader: verify into memory or an encrypted staging folder, then read with every
    chunk checked again.
  - New dependency: `chacha20poly1305` 0.10.1 (already in the lock and cargo-vet exempt; the
    exemption notes now name this use). `chacha20`, `poly1305` and this crate are optimised in
    dev builds (tests 41 s → 2 s).
  - Determinism: vectors in `vectors/v1/`, checked on macOS arm64 locally and on Linux x86_64
    and i686 in a new CI job, plus `vectors/check.py`, an independent re-derivation with the
    Python standard library.
- Evidence: `crates/backup-format/tests/{format,props,vectors,no_service_links_backups}.rs`;
  fuzz `backup_format` (about 1 million runs, no failure); `tests/bench.rs`.
- Consequences: M2 builds the stores on `ChunkSink` and `ChunkSource`. The vault's access hash
  moves to `songbird-proto` so that `api` can use it without linking the format.

## D-0119 — Prompt 10: the plan, and the owner's decisions it needs

- Date: 2026-11-19
- Status: accepted (owner, 2026-11-19, "Approve all": every recommendation)
- Decided by: owner, on the agent's plan `docs/reports/P10-plan.md`
- Context: Prompt 10 asks for a cloud-agnostic backup format (`crates/backup-format`), storage
  adapters (`crates/backup-storage`), the Songbird vault in `api` on RustFS, local export and a
  device-to-device transfer. What exists: an empty PROTOCOL §11, a mocked backup and transfer
  flow in the app with a 32-character mock key, our own S3 client, RustFS in compose, Padmé
  padding, the account deletion job. Missing: everything the prompt names, a WebDAV server and
  provider mocks for tests, and **account recovery**, which PROTOCOL §4.7 assigned to Prompt 10
  and without which a restore on a brand-new device cannot become a working account.
  aws-lc-rs has no XChaCha20-Poly1305.
- Options considered and evidence: in the plan ("What Prompt 10 starts from", "Findings").
- Decisions asked of the owner (recommendations first):
  1. the milestones as written, account recovery included;
  2. a 64-character Crockford base32 recovery key (256-bit secret, 64-bit check), created with
     the account and kept on the primary;
  3. the vault owned by an account (size, chunk count and generation known to the server, no
     times); unlinking re-decided with Prompt 11's anonymous credentials;
  4. recovery by the identity key's signature plus the PIN or a passkey when set; the transfer
     by a handover token from the old primary;
  5. a vault quota of 5 GiB and 100,000 chunks until Prompt 11;
  6. Google Drive, OneDrive and Dropbox adapters with mock servers now, the app's desktop sign-in
     once the owner registers the OAuth apps, mobile sign-in with the host projects;
  7. Apache httpd `mod_dav` as the WebDAV server in CI, one manual Nextcloud run.
- Agent decisions, unless the owner objects: `chacha20poly1305` 0.10.1 for XChaCha20-Poly1305;
  a keyed content-defined chunker (1/2/8 MiB), media per file, Padmé padding; chunk names by
  HMAC; the manifest's generation in the clear with the previous manifest's hash inside;
  protobuf sections with a minimum reader version; two-phase restore; backups by the primary
  only; an `Http` trait for adapters, SigV4 from `songbird-s3`; vault chunks streamed through
  `api` into a dedicated bucket; Noise `NNpsk0` on aws-lc-rs for the transfer; a new recovery
  key means a new vault; determinism checked on Linux x86_64, Linux i686 and macOS arm64; one
  branch and one PR.
- Consequences: M1 (`crates/backup-format`) starts once the owner approves.

## D-0118 — Camera: the `unsafe` exception marked for Semgrep, as D-0033's

- Date: 2026-11-18
- Status: accepted by the agent, following D-0033's precedent for an approved exception
- Decided by: agent
- Context: CI's Semgrep failed PR #68 with 55 blocking findings: `songbird-no-unsafe-allow` on
  the three platform modules' `#![allow(unsafe_code)]`, the registry's `unsafe-usage` on each
  `unsafe` block in them, and `args` on the probe's `std::env::args`.
- Decision: as `crates/alloc-count` does (D-0033), each module's allow carries a `reason` naming
  the owner's approval (D-0110 §5) and the review (D-0116), and each reviewed `unsafe` line its
  `// nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage` (62 lines in `apple.rs`,
  `android.rs`, `windows.rs`, each beside its `SAFETY:` comment). The probe's arguments choose
  its mode only (`// nosemgrep: rust.lang.security.args.args`). No rule was changed or
  disabled; any new `unsafe` still fails until it is reviewed and marked.
- Evidence: Semgrep 1.185.0 (CI's image, by digest) with `p/rust`, `p/secrets` and
  `.semgrep/` on everything PR #68 touches: 0 findings.

## D-0117 — The camera gate approved; the IJG licence for `jpeg-encoder` only

- Date: 2026-11-18
- Status: accepted (owner, 2026-11-18, "Approve both")
- Decided by: owner, on `docs/reports/CAM-gate.md`
- Decision:
  1. The camera gate: M1–M5 (D-0111 to D-0115) and the security review's fixes (D-0116). The
     gate's "Not done" items stay open: the iOS check on a physical iPhone, the Android scan on a
     device, Linux's portal and PipeWire, the app build on Windows ARM64, video clips, CI for the
     app workspaces and a pinned Gradle wrapper.
  2. `deny.toml` allows IJG as a per-crate exception for `jpeg-encoder` (desktop stills, pure
     Rust). IJG is permissive and asks for an acknowledgement in documentation; it is on the
     app's licences page (You › Help › App version and licences), with the camera's other new
     open-source parts.
- Consequences: no other crate may bring IJG without its own entry.

## D-0116 — Camera: the security review's fixes

- Date: 2026-11-18
- Status: accepted (owner, with the camera gate, 2026-11-18); `docs/reports/CAM-gate.md`, "Security review"
- Decided by: agent, on an independent read-only review of the whole camera diff
- Context: no high findings; three medium, three low, informational notes.
- Decision:
  1. Scanner and desktop reading threads are never joined on the UI thread: they end after
     their current frame or read, and publish nothing once stopped. QR decoding is capped at
     640×480; the `qr_decode` fuzz target reaches large, repeated patterns.
  2. V4L2 reads time out every 500 ms; Linux frame sizes are capped at 8192 and lengths checked
     before allocation.
  3. Apple: interruption, its end and runtime errors are observed and reported; a photo needs an
     active video connection (else `NotRunning`, never an Objective-C exception).
  4. Android: each session unbinds only its own use cases; the activity's stop closes every
     camera; the torch answer reflects the camera.
- Open: CI for the app workspaces (test, clippy, deny, audit); a pinned Gradle wrapper; Apple
  reconfiguration on the session queue; `jpeg-encoder`'s IJG licence (owner).

## D-0115 — Camera, milestone 5: photos in chat, the camera in calls

- Date: 2026-11-18
- Status: accepted by the agent within the approved plan (D-0110); report `docs/reports/CAM-M5.md`
- Decided by: agent
- Decision: the chat's camera sheet takes a photo through the session (stripped JPEG in memory,
  sent as an image message, bytes never on disk); a call's self-view shows the live camera while
  video is on and flips lenses. Sending the bytes and call frames wait for app-core (marked mock).
- Open: video clips (with the microphone module and encryption as they are written).

## D-0114 — Camera, milestone 4: Windows (Media Foundation) and Linux (V4L2)

- Date: 2026-11-18
- Status: accepted by the agent within the approved plan (D-0110); report `docs/reports/CAM-M4.md`
- Decided by: agent
- Decision:
  1. One shared desktop core (`desktop.rs`, no `unsafe`): a reading thread per capture, a pump
     routing frames, preview images with watchers, stills encoded in pure Rust
     (`jpeg-encoder`) and filtered.
  2. Windows: access from the camera consent store (no prompt exists for desktop apps),
     Media Foundation's source reader in NV12, a Direct2D preview.
  3. Linux: V4L2 through `v4l`'s safe API, a GTK picture preview.
- Evidence: Linux on a `v4l2loopback` camera: 1280×720 at the feed's rate, a clean JPEG, the
  link code read; tests and clippy clean on macOS, Ubuntu and Windows.
- Open: **Linux's camera portal with PipeWire** is not built. A Flatpak build needs it; native
  packages do not (the portal grants unsandboxed apps). Build it before a Flatpak exists. The
  full app was not built on Windows ARM64 (`aws-lc-sys` needs `clang-cl` in the VM).

## D-0113 — Camera, milestone 3: Songbird's Android host with CameraX

- Date: 2026-11-18
- Status: accepted by the agent within the approved plan (D-0110, question 1); report
  `docs/reports/CAM-M3.md`
- Decided by: agent
- Context: Android components are Java objects on `NshView`, and a packaged NSH app declares no
  permissions (D-0110 finding 2). The owner approved building the host's camera part now.
- Decision:
  1. `apps/android`: one Gradle module compiling NSH's Java sources from the `nsh-platform-android`
     the app resolves, Songbird's activity (NSH's `AppActivity` plus the camera) and the camera,
     with the Rust library and assets from `nsh package --target android` (`build.sh`).
  2. Java, not Kotlin; CameraX 1.6.2; no Play Services or ML Kit; QR decoded in Rust from the
     analysis frames' Y plane.
  3. A small shim in NSH's package reaches its three package-private activity helpers, so
     NSH's behaviour is used, not copied.
  4. Gradle dependency verification, strict, SHA-256 for all 272 components.
  5. No Google cloud backup or device transfer of the app's data (`allowBackup="false"`,
     data-extraction rules excluding every domain).
- Evidence: lint 0 errors; the six JNI entry points exported; on the emulator (Android 16): the
  explanation, the prompt only on "Continue", "No camera found", the live preview, the camera
  indicator.
- Consequences: the Gradle host exists before the rest of D-0099 (push) joins it. Scanning
  through the JNI frame path is still to be checked on a phone or an emulator with a camera
  macOS lets it use.

## D-0112 — Camera, milestone 2: AVFoundation from Rust on macOS and iOS

- Date: 2026-11-18
- Status: accepted by the agent within the approved plan (D-0110); report `docs/reports/CAM-M2.md`
- Decided by: agent
- Context: M2 of the camera plan. NSH 0.6 registers `#[native_components(ios)]` in the packaged
  app (D-0110 finding 1), so one Rust module serves both Apple platforms.
- Decision:
  1. `apps/camera/src/apple.rs`, the only module allowed `unsafe` so far: `objc2` bindings of
     AVFoundation, Core Media and Core Video, a `SAFETY:` comment on every block.
  2. One `AVCaptureSession` per capture, started and stopped on its own serial queue (both
     block); a registry by preview id lets the `songbird/camera` component attach a preview
     layer on the main thread.
  3. QR through `AVCaptureMetadataOutput` only when the device lists the QR type; otherwise NV12
     frames to the `rqrr` scanner (the built-in camera of this Mac lists none).
  4. Photo delegates are held by the capture until called; stills go through the M1 filter.
  5. Purpose strings in `nsh.json` `ios.infoPlist` and `macos.infoPlist`; the
     `com.apple.security.device.camera` entitlement on macOS.
- Evidence: the on-device probe on this Mac: 1080p NV12 at 30.6 frames/s, a 1920×1080 JPEG with
  no EXIF or GPS, a link code read once through Continuity Camera.
- Consequences: the iOS camera check needs a physical iPhone (the Simulator has none); the
  probe documents how to run without the app (inside a bundle with a purpose string).

## D-0111 — Camera, milestone 1: one interface, newest-wins mailboxes, real QR codes, strict code formats

- Date: 2026-11-18
- Status: accepted by the agent within the approved plan (D-0110); report `docs/reports/CAM-M1.md`
- Decided by: agent
- Context: M1 of the camera plan: the interface, fakes and QR, before any platform code.
- Decision:
  1. `apps/camera` (`songbird-camera`) holds the interface (`Backend`, `Capture`, `Sink`) and
     everything shared (mailboxes, frames, QR decoding, the JPEG filter, `FakeCamera`), each
     module `#![forbid(unsafe_code)]`; the crate denies `unsafe` and only platform modules (M2–M4)
     will allow it. `apps/ui` forbids `unsafe`.
  2. Camera threads reach the app through bounded mailboxes where the newest wins (32 events,
     2 frames): a stalled reader drops the oldest and never blocks the camera. No `futures` or
     channel crate: a mutex, a queue and a waker.
  3. Sessions run only while their screen shows them, the app is not in the background (a call
     on a desktop excepted) and access is granted; the system prompt only on a press.
  4. Codes: `SONGBIRD:LINK:<hex>:<hex>` and `SONGBIRD:SAFETY:<60 digits>`, upper case for QR's
     alphanumeric mode, parsed case-insensitively and strictly in `features::devices::codes`;
     link codes only from the live camera, with a confirmation before linking. The typed
     fallback on the new device is removed.
  5. `qrcode` 0.14.1 draws every code (one SVG path, light plate, 4-module quiet zone,
     error correction M); `rqrr` 0.11.0 decodes, frames capped at 1280×720 and 8192 a side.
  6. Stills are filtered to their image and orientation (a fresh 36-byte EXIF holding only the
     orientation, when not upright); everything after EOI is dropped.
- Consequences: Prompt 9's `link.rs` (PR #67) moves to `codes::link_code` and `codes::parse`.
  Platform code (M2–M4) implements `Backend` and `Capture` and is tested through the same
  screens. New dependencies: `rqrr` (with `g2p`, `lru`), `qrcode`.

## D-0110 — The native camera module: the plan, and the owner's decisions it needs

- Date: 2026-11-18
- Status: accepted (owner, 2026-11-18, "approve all on the camera plan": every recommendation).
  D-0101 to D-0109 are left to Prompt 9 (PR #67).
- Decided by: owner, on the agent's plan `docs/reports/CAM-plan.md`
- Context: the owner rejected linking a device by pasting a text code and asked for native
  camera code on each platform, since the camera also serves photos and videos in chat and
  video calls. NSH 0.6 has no camera API (`nsh-core` and `nsh-base` have only the system
  photo picker), and every scanner, preview and QR code in `apps/ui` is a mock.
- Findings (read in the NSH 0.6 sources, cited in the plan):
  - `#[native_components(ios)]` exists, and the iOS runner `nsh package` generates registers
    it; `nsh.json`'s `apple.infoPlist` takes the purpose string. So the iOS camera can be Rust
    in the packaged app, and Prompt 8's finding 7 is corrected for iOS components (not for the
    extension, PushKit or CallKit).
  - Android components are Java objects registered on `NshView`; the packaged `AppActivity`
    is `final` and the manifest takes no permissions. The Android camera needs Songbird's
    Gradle host.
  - Windows components draw into Direct2D (no child window); macOS gives an `NSView`, Linux a
    `gtk::Widget`.
- Options considered: Swift and Kotlin modules in both host projects (the brief) vs Rust
  everywhere NSH lets Rust register components (macOS, iOS, Windows, Linux) and Kotlin only
  on Android; Apple's metadata output vs a Rust decoder on Apple; `qrcode` vs `qrcodegen` vs
  `fast_qr` to encode; `rqrr` vs `rxing` vs `quircs` to decode; Media Foundation vs WinRT
  `MediaCapture`; the camera portal with PipeWire vs V4L2 on Linux.
- Recommendation (each for the owner):
  1. One crate `apps/camera` (`songbird-camera`) with one interface (`Camera`, `Session`,
     states for access denied, restricted and unavailable, a bounded newest-wins frame
     receiver) and a `FakeCamera` for headless tests; `apps/ui` keeps no `unsafe`.
  2. AVFoundation in Rust (`objc2-av-foundation`) for macOS and iOS with
     `AVCaptureMetadataOutput` for QR; CameraX in a minimal `apps/android` host now, with QR
     decoded in Rust (`rqrr`) and no Google service; Media Foundation on Windows; the camera
     portal and PipeWire on Linux, V4L2 without a portal.
  3. `qrcode` 0.14.1 without default features to draw real codes; the link code upper case
     (alphanumeric mode, version 5).
  4. Link codes read only from the live camera, a link scheme distinct from invites, and a
     confirmation naming what linking gives (the 2025 phishing of Signal's linking).
  5. `unsafe` allowed in `songbird-camera`'s platform modules only, as a recorded exception.
- Consequences: the Android host is built before the rest of D-0099's deferred work; the iOS
  host stays deferred. iOS checks need a physical iPhone. Nothing changes on the server or in
  THREAT_MODEL §1. Calls get the local preview now and send frames once app-core (A2) and
  LiveKit are in the app.

## D-0109 — The Prompt 9 gate approved

- Date: 2026-11-18
- Status: accepted by the owner
- Decided by: owner ("Approve the gate")
- Context: `P09-gate.md`: the four gate items pass. Fast CI is green. The live suites are green,
  except two api tests that need a 127.0.0.2 source address, which this Mac lacks. The security
  review's findings are fixed (D-0108).
- Decision:
  - M1–M6 and the review's fixes are approved.
  - So are the threat-model rows: §1 (the record store, storage objects and their throttles,
    discoverability, group adds from contacts, sealed presence, nudges, supervision), §3.26, the
    completed §4 and the §5 table.
- Consequences:
  - PR #67 may leave draft. Merging stays the owner's call.
  - Still open: the Article 8 ages to confirm with counsel before release; linking between two
    real phones; presence and nudges from the app once app-core (A2) exists.

## D-0108 — Prompt 9: the security review's fixes

- Date: 2026-11-18
- Status: accepted; part of the Prompt 9 gate (`P09-gate.md`, "Security review")
- Decided by: agent, on an independent read-only review of the whole Prompt 9 diff (a separate
  agent given the code and the specifications, not the reports' conclusions)
- Context: one high finding, four medium, seven low and four informational. Each was checked in
  the code before fixing.
- Decision (finding → fix):
  - **H1** A supervised child could turn "anyone may send" on and be reached without a request.
    Fix: a profile upload opening the account answers 403 `supervised` when message requests are
    locked off, and installing such a policy closes the account.
  - **M1** A later policy could push the unlink date out without limit. Fix: the date may only
    move earlier (409 `date`).
  - **M2** `PUT /v1/supervision` answered differently for supervised accounts. Fix: a signed
    policy for another account is refused with one answer (403 `account`) whatever its state.
  - **M3** A nudge sent as an ordinary ephemeral event got around the attention budgets and blocks.
    Fix: the server marks each event in the ephemeral lane with its class, and delivery hands
    attention events over in their own frame (`0x84`, `Event::Attention`). Apps honour a nudge only
    from it.
  - **M4** Linking a second child replaced the key for the first. Fix: a link in force is never
    replaced; the screen says to unlink first.
  - **L1** A parent's later policies named the parent's account to the server. Fix:
    `PUT /v1/supervision/update`, unsigned, authorized by the policy key alone and throttled per
    IP range; one answer for a bad signature and for no policy in force.
  - **L2** The group-add checks revealed supervision to strangers. Fix: the contacts-only check
    runs before the approval check.
  - **L3** The six digits could be ground by someone relaying the codes. Fix: commit then reveal
    (the parent's first code carries only a commitment; key and secret come after the child's
    code), and the child's phone installs only after the digits are compared.
  - **L4** The app lock's wait could be skipped by moving the clock. Fix: the wait is saved as time
    left and counted down on the monotonic clock. "Lock after" locks if either clock says the time
    is up, or the wall clock went backwards.
  - **L5** Storage write budgets counted requests, not records. Fix: a second, cost-weighted
    budget per record written (60,000 an hour, burst 40,000).
  - **L6** Client rules showed how many were on by their length. Fix: padded to 64 bytes.
  - **L7** Linking a device failed on accounts with a PIN. Fix: the new device asks for the PIN
    and sends it with the same request; the token is spent only after the factor checks out.
  - **I1** A device that never scanned the parent's code showed the server's rules unchecked.
    Fix: it says it can't check them.
  - **I2** An age giving no unlink date started supervision ending at once. Fix: linking stops.
  - **I4** Presence batches answered 401 or 204 depending on which devices exist. Fix: always 204;
    a refused batch reaches nobody.
  - **I3** (secrets in plain app storage) is the known A0 mock: the platform keystore comes with
    the host projects. Recorded, not changed.
- Evidence:
  - the parental gate (H1, M1, M2, L1);
  - the nudge gate (M3: a nudge sent as ephemeral never arrives as attention);
  - the presence gate (I4);
  - `a_child_accepts_only_the_first_policy_meant_for_it` and
    `the_link_code_matches_on_both_sides` (L3);
  - `client_rules_open_only_for_their_child_and_version` and
    `the_commitment_binds_the_key_and_the_secret` (L6);
  - `closing_the_app_does_not_reset_the_wait` (L4);
  - the frame proptests (`0x84`).
- Consequences:
  - The parental linking flow has five steps, and the parent's later policies go unsigned.
  - Not exercised between two real phones yet: device and parental linking, and the PIN step
    (P09-M6 "Not verified").

## D-0107 — Prompt 9, milestone 6: the app's presence, profiles, nudges, contacts, device and parental linking

- Date: 2026-11-18
- Status: accepted for the milestone (agent, under the approved plan D-0101); its threat-model rows
  were approved by the owner on 2026-11-18 with the gate (D-0109)
- Decided by: agent (with owner approval of the plan, and of the camera plan D-0110: link codes
  only from the live camera)
- Context: the app's side of M2–M4, and linking (devices and parent with child) now that the
  camera exists (PR #68, merged into this branch at the owner's word).
- Options considered:
  - Device linking: a pasted or typed code (rejected by the owner) or the live camera (chosen).
  - The first parental policy: relayed sealed through a provisioning channel, or shown as a
    third QR code. The relay was built first and replaced: the parent's signed write followed by
    the child's install would let the server tie the two accounts by timing, against D-0105.
    Chosen: the policy as a code; it is about 200 bytes.
  - A newly linked device: re-keying its replica, or an empty replica under the account's key.
    Re-keying was rejected: its first-run defaults are stamped later than the phone's choices and
    would overwrite them on the first sync. Chosen: an empty replica.
- Evidence:
  - `a_linked_device_reads_the_account_settings_and_a_rotation_shuts_out_the_old_key`;
  - `a_waiting_device_shows_a_link_code_the_main_phone_reads`;
  - `a_link_request_proves_its_keys_and_the_confirmation_key`;
  - `a_child_accepts_only_the_first_policy_meant_for_it` (another account, date or key, a later
    version or an unlinking: refused);
  - `parental_codes_round_trip_and_stay_apart` (no parental code is ever read as a link code);
  - the presence lane's tests (`invisible_sends_nothing_ever`, one send per debounce, a batch
    only for sealed devices with their combined key);
  - `nothing_is_sent_without_known_devices` (nudges);
  - the contacts, profile and supervision unit tests; the app's 199 tests.
- Decision:
  - `backend::presence`: the `Presencer` from the privacy settings and the lifecycle, sending
    sealed batches.
  - `backend::profile`: profiles sealed for contacts, a key rotation when a field narrows to
    Nobody.
  - `backend::nudge`: confirmed once, ever.
  - `features::contacts` and `store::ext_contacts`: saved contacts are `k/` records.
  - `backend::link`:
    - the new device shows `SONGBIRD:LINK`;
    - the main phone links what its camera read, after the confirmation;
    - the storage key goes in provisioning v2;
    - logging a device out signs a list without it;
    - the key is rotated when the main phone is left alone.
  - Parental linking: three codes (`SONGBIRD:SUPERVISE`, `SONGBIRD:CHILD`, `SONGBIRD:POLICY`,
    PROTOCOL §10.6).
- Consequences:
  - Presence and nudges send nothing until app-core (A2) can seal for contacts' devices, which
    the mock's contacts lack. No plaintext is ever sent.
  - With other devices still linked, a logged-out device keeps the storage key until A2 delivers a
    new one end to end (D-0106).
  - The live linking flows (devices, parent and child) are built and unit tested. They have not
    yet run between two real phones.

## D-0106 — Prompt 9, milestone 5: the app's settings saved, synced and enforced; app lock; proxy dialing

- Date: 2026-11-18
- Status: accepted for the milestone (agent, under the approved plan D-0101); its threat-model rows
  were approved by the owner on 2026-11-18 with the gate (D-0109)
- Decided by: agent (with owner approval of the plan: every Settings row made real except
  Prompts 10, 11 and 14's)
- Context: every setting saved, synced across devices or kept on one, and the server-enforced ones
  written to the server. Also the app lock, the two-step PIN, the account report, deletion, and
  dialing through a Songbird proxy.
- Options considered:
  - Settings: one JSON blob, or a record per setting on `songbird-sync` (chosen: per-key merge,
    PROTOCOL §10.2).
  - The app lock's passcode: kept, or only a salted slow hash (chosen: PBKDF2-HMAC-SHA256,
    600,000 rounds).
  - Wrong guesses: counted in memory, or saved on the device (chosen, after a first build that
    reset on restart).
  - Proxy dialing: a plain TCP relay or TLS-in-TLS with the inner session's channel binding
    (chosen).
  - The storage key when a device is removed:
    - rotate always, which strands the other devices until A2 can tell them;
    - rotate only when the main phone is left alone (chosen until A2).
- Evidence:
  - `every_synced_and_device_setting_round_trips`, `device_only_settings_are_never_records`,
    `two_devices_converge_through_the_store`, `settings_survive_a_restart` (headless, real
    engine);
  - `the_app_opens_locked_and_only_the_passcode_opens_it`, `closing_the_app_does_not_reset_the_wait`,
    `a_passcode_is_kept_only_as_a_salted_slow_hash`, `wrong_guesses_wait_longer_and_longer`;
  - `a_client_reaches_delivery_through_a_proxy_link` (e2e through the real relay to a TLS
    delivery node);
  - the storage live suite (4 of 4) and the P04/P05/P09 gates.
- Decision:
  - `backend::records`:
    - the codec tables `SYNCED` and `DEVICE`;
    - `restore`, `changed`, `schedule`, `periodic`, `under`, `put`;
    - the HTTP `Remote`;
    - `storage_key`, `adopt_key`, `rotate_key`.
  - `backend::account`: the server settings, the PIN, the export and its summary.
  - `backend::lock` and `features::lock`.
  - `crates/client`: `ProxyRoute`, with the proxy-link parser moved to `songbird-types`.
- Consequences:
  - The app lock is a gate in the app, not storage encryption: the device's own protection
    guards the app's storage (THREAT_MODEL §3.26).
  - Face ID and fingerprints come with the native host projects.

## D-0105 — Prompt 9, milestone 4: parental supervision with a per-child policy key

- Date: 2026-11-18
- Status: accepted for the milestone (agent, under the approved plan D-0101); its threat-model rows
  and the compliance table were approved by the owner on 2026-11-18 with the gate (D-0109)
- Decided by: agent (with owner approval of the plan, question 8: no parent identity or birth date
  on the server; a supervised child may delete their own account)
- Context: parental controls with in-person linking, a policy signed by the parent, server
  enforcement of what it can see (requests, discoverability, group adds), clients enforcing the
  rest, unlinking by the parent or at an age set at linking, GDPR Article 8.
- Options considered: storing the parent's account and checking that its devices sign (the server
  would learn who parents whom) or a fresh policy key per child (chosen); client rules in the clear
  (the server would learn quiet hours and the like) or encrypted under a secret shared in person
  (chosen); updates only through the child's devices (a child could withhold them) or from any
  device, authorized by the signature (chosen).
- Evidence: `a_parents_policy_locks_rules_and_only_the_parent_or_the_date_ends_it` (gate P09: the
  first policy only from the child's primary, forged 403, locks 403 `supervised` for every device,
  replay 409, the parent's update applies, the `superv` row's fields, unlinking, the date);
  `a_supervised_child_joins_a_group_only_with_the_parents_approval` (groups gate: no approval,
  another group, expired, too far ahead, another key: 403; the parent's: 200); unit tests of the
  policy encoding, client rules, unlink dates and the consent table.
- Decision:
  - `songbird_proto::supervision` (policy and approval formats); `songbird_accounts::supervision`
    (`superv`, locks `sv_*` and `grp_approval` on the account row, `put_supervision`,
    `supervisions_due`, `end_supervision`); locks checked in `set_flag` and `set_requests_off`.
  - `PUT` and `GET /v1/supervision`; `Group-Add-Approval` on commits and joins; the worker's sweep.
  - `songbird_content::supervision`: `PolicyKey` (sign, approve), `ClientRules` (sealed under the
    link secret), `link_code`, `unlink_at`, `CONSENT_AGES`.
- Consequences: the app (M6) runs the parent's and child's flows on these. The consent table must
  be confirmed by counsel before release (THREAT_MODEL §5).

## D-0104 — Prompt 9, milestone 3: sealed presence batches, nudges in an attention class

- Date: 2026-11-18
- Status: accepted for the milestone (agent, under the approved plan D-0101); its threat-model rows
  were approved by the owner on 2026-11-18 with the gate (D-0109)
- Decided by: agent (with owner approval of the plan)
- Context: encrypted presence and last seen to allowed contacts through the ephemeral lane, a
  batched fan-out reusing the send path, debouncing and rate limits, invisible sending nothing; a
  nudge in an attention class rate-limited per pair (D-0101 questions 3 and 4).
- Options considered: identified presence on the WebSocket (the server would see each user's
  contact list at every change) or sealed batches over HTTP (chosen, owner's answer to question
  3); presence budgets per recipient account (one Valkey call per account, 500 per batch) or per IP
  range counted per device (chosen; the access key already limits who can address whom); last seen
  stored on the server or carried only in ephemeral presence (chosen, question 4).
- Evidence: `presence_reaches_only_contacts_and_invisible_sends_nothing` and
  `nudges_are_held_to_their_budgets_and_blocks_drop_them` (`tests/e2e/tests/gate_p09.rs`, a
  delivery node, `api`, the registry and `valkey-hot`); proptests `invisible_never_sends_anything`
  and `sends_are_debounced_and_the_last_state_is_always_sent`; `presence_batch_latency`: a
  1,024-device batch (205 KiB, 16 devices online) p50 3.2 ms, max 10 ms over 19 runs on an Apple
  M5 Pro, compose stack, in-process router.
- Decision:
  - `PUT /v1/ephemeral/sealed` (`songbird_proto::ephemeral::SealedBatch`) in `api`'s profiles,
    behind the sealed-sender flag; the directory snapshot for keys; `Submit::ephemeral` routes
    through the router `api` already has (publish-only Valkey in production).
  - Client frame `0x04 Attention`; `Gate::attention` (budgets `q:n:` per pair, `q:m:` per
    sender; blocks); `Client::attention`; metrics `delivery_attention_routed`/`_dropped`.
  - `Content.presence` (17) and `Content.attention` (18); `songbird_content::presence::Presencer`
    with a 5 s debounce, reply once per contact per minute, last seen to the minute, invisible
    silent; the stored `Nudge` kind superseded.
- Consequences: the app (M6) runs `Presencer` and sends sealed batches with its contacts' keys,
  and nudges over its connection. Revisit the per-range budget with real NAT sizes.

## D-0103 — Prompt 9, milestone 2: discoverability, group adds from contacts, the profile's contents

- Date: 2026-11-18
- Status: accepted for the milestone (agent, under the approved plan D-0101); its threat-model rows
  were approved by the owner on 2026-11-18 with the gate (D-0109)
- Decided by: agent (with owner approval of the plan)
- Context: the prompt's server-enforced settings (username discoverability, who may reach you,
  inactivity, plan), "who can add me to groups" (D-0101 question 6), and statuses and the about
  line in the encrypted profile with a "profile changed" signal.
- Options considered: discoverability off hiding the username from links too (breaks the links
  and QR codes the user handed out) or only from lookups by name (chosen: a lookup through one of
  the account's own link handles still resolves); group adds gated per added account with a key
  each, or one XOR of all gated accounts' keys as broadcasts do (chosen: one answer whichever
  account was missing); a server default of "contacts" for group adds (would refuse adds for every
  existing account and test) or "everyone" with the app setting "contacts" at registration
  (chosen).
- Evidence: `a_hidden_account_is_found_only_through_its_own_link` (usernames live: 404 as for an
  unknown name, a wrong link 404, the own link 200, a linked device 403 when loosening);
  `group_adds_from_contacts_only_need_the_access_key` (groups gate, 13 of 13 pass: no key and a
  wrong key 403 with nothing stored, the right key 200, a join request exempt, "everyone"
  unchanged); `profiles_round_trip_bound_to_their_version`, `a_status_disappears_at_its_expiry`,
  `fields_are_bounded_and_a_full_profile_fits_the_server_limit`.
- Decision:
  - `account.hidden` and `account.grp_contacts`; `GET /v1/account/settings`,
    `PUT /v1/account/discoverable`, `PUT /v1/account/groups`; loosening by the primary only, in
    the transaction; the directory snapshot carries `groups_contacts`.
  - Lookups take an optional `link` handle; one SurrealQL statement of the same work in every case.
  - Commits take `Group-Add-Access-Key`; exempt: the committer's account and accounts with a
    pending join request.
  - `songbird_content::profile`: `ProfilePlain` (name, about, status with emoji and expiry,
    avatar, links), sealed with AES-256-GCM-SIV under a key from the profile key, the version in
    the AAD, padded to 256 bytes; `Content.profile_changed` (tag 16).
  - THREAT_MODEL §4 lists every server-enforced setting; plan is reserved for Prompt 11, parental
    supervision for M4.
- Consequences: the app (M5) sets "contacts" at registration, sends `profile_changed` after
  edits, and adds the header when it adds contacts to groups. M4 makes a supervised account's
  rules unloosenable.

## D-0102 — Prompt 9, milestone 1: the account record store, with a manifest and a hybrid logical clock

- Date: 2026-11-18
- Status: accepted for the milestone (agent, under the approved plan D-0101); its threat-model rows
  were approved by the owner on 2026-11-18 with the gate (D-0109)
- Decided by: agent (with owner approval of the plan)
- Context: settings, chat preferences and contacts must sync across devices without the server
  seeing them, converge whatever order devices sync in, and survive a server that misbehaves
  (D-0101 questions 2 and 10).
- Options considered: per-record last writer wins alone (simpler; the server can withhold or roll
  back records unseen); Signal's storage service (fresh IDs, an encrypted manifest that only moves
  forward); a manifest listing every ID (rewritten whole at each write: 160 KiB at 10,000
  records). Chosen: fresh IDs per write and a **small** manifest holding the version and a digest
  of the ID set (76 bytes), written in the same compare-and-swap; the ID list is read separately
  only when the version moved.
- Evidence:
  - `crates/sync/tests/convergence.rs`: proptest of 2 to 4 devices, ±1 h clock skews, offline
    edits, deletions and random sync orders (512 cases): every device ends with the newest edit
    of each key by stamp; a clock days ahead never pins a key; a delete and an offline edit
    converge; tombstones go after 90 days and stale edits do not come back; withheld, swapped
    and rolled-back records are refused; a key rotation rewrites everything.
  - `services/api/tests/storage_live.rs` (SurrealDB, `valkey-hot`, `valkey-jobs`, `RustFS`):
    replicas over HTTP converge; eight concurrent writers lose no edit; caps, lengths, versions,
    other accounts and pending devices are refused; objects are the account's own; deletion
    leaves nothing; latency below.
  - Latency on an Apple M5 Pro (48 GB, macOS 27.2.1), compose stack, one `api` in the test
    process: first write of 500 records 93 ms; a one-record sync p50 24 ms, p99 113 ms; a sync with
    nothing new p50 5.6 ms, p99 36 ms; a fresh device reading 501 records p50 30 ms, p99 36 ms.
    Development numbers, not the production host class.
  - Fuzz target `storage` (every server decoder; the client's record and manifest openers).
- Decision:
  - `songbird_proto::storage` (wire), `songbird_accounts::storage` (rows `srec`, `sobj`; the
    store's version and manifest on the account row), `services/api/src/storage.rs`
    (`[api.storage]`), the new client crate `crates/sync` (sans-IO: HLC, records, manifest,
    merge, sync loop, key rotation, an in-memory reference server).
  - Records padded with Padmé from **256 bytes** (the plan said 64: at 64 two small settings
    differed in size; at 256 most settings share one size); the server refuses other lengths.
  - AES-256-GCM-SIV; a record key per ID from HKDF; zero nonce for records (one key each, never
    rewritten), random nonce for the manifest.
  - HLC with a 24 h follow bound; a write always beats the key's current stamp; tombstones
    and stale local edits expire after 90 days.
  - Caps per account: 10,000 records, 16 MiB, 16 objects of 2 MiB; a write may carry 20,000
    deletions and 20,000 insertions, so a key rotation is one atomic write.
  - The storage key travels in the provisioning message version 2; rotated keys and "fetch now"
    travel in a new `storage` sync message; `settings` sync is superseded.
  - No write time is stored.
- Consequences: M2 to M6 keep everything they sync in the store; the app's settings (M5) define
  each value's encoding (PROTOCOL §10.2). Rotation on device removal is the app's step (M5).
  Revisit the caps with real usage; revisit the 24 h bound if clocks on real devices drift more.

## D-0101 — Prompt 9: the plan, and the owner's decisions it needs

- Date: 2026-11-18
- Status: accepted (owner, 2026-11-18, "Approve all": every recommendation; a supervised child
  may delete their own account)
- Decided by: owner, on the agent's plan `docs/reports/P09-plan.md`
- Context: Prompt 9 asks for encrypted settings sync, server-enforced settings, presence and
  last seen, statuses, nudges, scenes and sound stickers, contacts sync and parental controls.
  The owner widened the scope on 2026-11-18: every setting on the app's Settings screens made
  real, except those later prompts own (backups, Prompt 10; plans, Prompt 11; WhatsApp, Prompt
  14). What exists: message requests and the inactivity period (server-enforced), profiles
  (one encrypted blob), the ephemeral lane (one device per frame, identified, ungated), a
  stored `Nudge` kind, pack kinds for scenes, sounds and emoticons, and a mocked app whose
  settings are neither saved nor synced. Missing: an account record store, an HLC, username
  discoverability, a profile-changed signal, batched presence, an attention class, contacts,
  parental controls, app-core.
- Options considered and evidence: in the plan ("What Prompt 9 starts from", "Findings", "Every
  setting, and where it lands").
- Decisions asked of the owner (recommendations first):
  1. the scope inventory as written; host-only rows (biometrics, screenshot blocking, app
     switcher, passkeys) after the whole app is built;
  2. fresh record IDs per write and an encrypted manifest in the same compare-and-swap;
  3. presence sealed, batched and gated by the recipients' access keys;
  4. last seen through the ephemeral lane only, no new server state;
  5. app lock by an in-app passcode now;
  6. a server-enforced "contacts only" bit for group adds, proved by the access key;
  7. "My contacts" and "Nobody" for photo, about and status;
  8. parental controls with a per-child policy key unlinked to the parent's account, rule bits,
     a version and an unlink date, never the parent's identity or the birth date; and whether a
     supervised child may delete their own account (recommended yes);
  9. WhatsApp's defaults (contacts see last seen and online; receipts and typing on).
- Agent decisions, unless the owner objects: `crates/sync` shared with app-core; HLC with a
  24-hour clamp and 90-day tombstones; Padmé padding and write counters; AES-256-GCM-SIV under
  per-record keys; the storage key in provisioning v2 and rotated on device removal; caps
  measured in M1; custom wallpapers as storage objects; nudges identified in an attention class
  with pair and sender budgets, the stored `Nudge` kind removed; discoverability off keeps links
  and QR codes working; `SettingsSync` and `starred` sync replaced by records; the pack item
  limit lowered to 16 MiB; proxy dialing in `crates/client`; one branch and one PR.
- Consequences: M1 (the record store) starts first.

## D-0100 — Prompt 8: the security review's fixes

- Date: 2026-11-18
- Status: accepted; part of the Prompt 8 gate (`P08-gate.md`, "Security review")
- Decided by: agent, on an independent read-only review of the whole Prompt 8 diff (a separate
  agent given the code, configuration and documents, not the reports' conclusions).
- Context: no high findings; two medium, five low, three informational.
- Decision:
  1. **The post-rollout check printed other containers' secrets** (medium): it ran `docker
     inspect` whole, so LiveKit's keys and Valkey passwords on the calls hosts could reach
     Ansible's output. Now a `--format` template returns each container's name, mount sources
     and environment variable *names* only (cut at `=`), the task is `no_log`, and the name check
     accepts Docker's and podman's forms. Checked against a local container: names only.
  2. **The token move could revive a deleted device's token** (medium): during a rolling deploy a
     row still in the registry escaped deletion, and the next `api` start moved it back.
     - The worker now deletes and verifies push rows in both the push database and the registry
       (`PushStore::delete_legacy`, `count_legacy`) until every environment has moved.
     - The registry keeps the old table defined, empty once moved, so that works.
     - The move is one idempotent `UPSERT … SET sealed = sealed ?? $s`, so two `api` instances
       moving at once neither fail nor overwrite a newer registration.
     - Test: `push_registrations_live_apart_and_old_rows_move_once` (concurrent moves; a legacy
       row deleted with its device is never moved back).
  3. **Parent-folder mounts escaped the check** (low): a mount of `/`, `/etc`, `/etc/songbird`
     or `/etc/songbird/secrets` now fails it too.
  4. **The push uid was shared** (low): every Songbird container ran as 65532, so a process
     escaping another service's container could read the provider keys. Push now runs as its own
     uid (`push_uid`, 65533), which owns its secrets and TLS files. The xtask scope check stays
     lexical and advisory; the post-rollout check enforces.
  5. **Any value of `SONGBIRD_PREVIEW_BUILD` made a preview build** (low): now exactly `1`, in one
     constant (`PREVIEW_BUILD`, tested).
  6. **Monitoring could be stopped silently, and alerts carried private addresses** (low):
     - the lifecycle API is off; reloads go by `SIGHUP` after `promtool check config` and
       `amtool check-config`, and a bad configuration fails the run;
     - SMTP and webhook values are JSON-escaped;
     - alerts leave without the `instance` label (private IP:port), and summaries name the
       inventory `host`. Rule tests updated and passing.
  7. **Ring deadlines and clock skew** (low/info): the deadline is set on `api` and checked on
     `push`. Every host runs `chrony` (common role). The residual risk: a push host more than
     30 s ahead drops rings, one behind sends them late by the skew. Recorded, not changed.
  8. **The ring stream's timing in `valkey-jobs`** (info): now a threat-model §1 row.
  9. **What `SILENT` reveals** (info): the §1 row now says the server learns "a receipt or sync",
     as with Signal's `urgent=false`.
  10. **Registry credentials of `api` and `worker`** (info): the separation of the push database
     holds against the backup user and the push service. `api` and `worker` must also use
     registry users other than SurrealDB's root before production. Listed in the gate.

## D-0099 — Prompt 8, milestones 4 and 5 (first part): the iOS notification extension and on-device checks; what waits for the owner

- Date: 2026-11-18
- Status: in progress; reports `docs/reports/P08-M4.md`, `docs/reports/P08-M5.md`
- Decided by: agent, with the owner's go-ahead to download the iOS tooling and use the local
  Android SDK (2026-11-18)
- Built:
  - `apps/ios/NotifyRules` (Swift package, 6 tests): what the Notification Service Extension
    shows, from the user's preferences in the App Group, the same rules as
    `apps/ui/src/features/notify.rs`.
  - `apps/ios/NotificationService`: the extension (`chat.songbird.app.notify`), and
    `apps/ios/build-simulator.sh`, which builds the app with `nsh package --target
    ios-simulator`, compiles the extension for the simulator, puts it in the app and signs both
    ad hoc (no Apple account needed).
  - Preview builds (debug, or `SONGBIRD_PREVIEW_BUILD`) show the Calls tab's test rows and honour
    `SONGBIRD_DEMO_ARRIVALS`, to exercise notifications on devices; release builds never do.
- Checked on devices:
  - **iOS Simulator** (iPhone 18 Pro Max, iOS 27.2): `simctl push` of the exact payload our APNs
    client sends is delivered as a banner (authorization granted); the extension is installed
    and registered, but the simulator does not start service extensions for `simctl push`, so
    the extension runs only with a real APNs delivery (needs the registered bundle ID).
  - **Android emulator** (Pixel, Android 36, Google APIs): the app's notifier posts "Ana Popescu ·
    Incoming voice call" (tag `chat:1`, importance high) for a test call, read back with
    `dumpsys notification` and seen in the shade.
  - **macOS**: the notifier fires for a message and a call while the window is closed to the
    tray, and NSH hands both to the system, which refuses them: "Notifications are not allowed
    for this application" (an ad hoc signed build that was never granted permission). Allowing
    Songbird in System Settings › Notifications, or a signed build, shows them.
- Not built yet, and why:
  - The Xcode and Gradle **host projects** that register for remote pushes (APNs token, PushKit
    with CallKit, FCM, UnifiedPush, ConnectionService) and send the token to `PUT /v1/push`: a
    packaged NSH app cannot hold them (D-0094 finding 7). Real APNs needs the bundle IDs and a
    provisioning profile, FCM the Android app in Firebase `songbird-6fab1`
    (`google-services.json`): the owner's steps (D-0094 §2, §5).
  - VoIP and CallKit: PushKit does not deliver to the Simulator; needs a physical iPhone.

## D-0098 — Prompt 8, milestone 6: desktop notifications decided on the device; close to the tray; the real login item

- Date: 2026-11-18
- Status: accepted (agent, under D-0094's approved plan, finding 10); report `docs/reports/P08-M6.md`
- Decided by: agent
- Context: desktops use no push service (D-0094): the app keeps its connection while it runs.
  The app had the tray icon and the settings switches, but nothing raised a notification, closing
  the window ended the app, and "Open at login" was a mock (NSH 0.5 had no API; 0.6 has one).
- Decision (`apps/ui`):
  - **One rule set, pure** (`features::notify::decide`): a message notifies unless its kind is
    switched off (direct, groups), the chat is muted, or the user is reading that chat with the
    window focused; reactions follow their own switches; a call rings even in a muted chat and
    even in the open chat; hidden content shows "Songbird" and "New message" / "Incoming call"
    only; no sound when sounds are off. The mobile notification extensions use the same rules
    (M4, M5).
  - **Decided at arrival.** The store tells the notifier at once (`Store::arrive`,
    `on_arrival`), not through an effect: an effect runs later, with the chat and settings as
    they are then (a headless test caught a muted chat notifying because it was unmuted before
    the effect ran), and sees only the last of two messages in one batch.
  - The notifier asks for permission once, keeps the badge at the unread count, and opens the
    chat (and the window) a pressed notification is about.
  - **Close to the tray:** while the tray icon shows, closing the main window hides it
    (`close_on_press: false`, `on_close_press` → `hide`), and the app stays connected; quit from
    the tray menu or the app menu. Without the icon, closing works as the system's does. The tray
    choice is remembered.
  - **Open at login** through NSH 0.6 (`set_launch_at_login`, `launch_at_login`), read again
    whenever the switch shows; a refusal puts the switch back with a toast.
  - Dev-dependencies `nsh-engine` and `nsh-testing` 0.6.0 (the same release as `nsh-core`, NSH's
    own test harness) for tests on the real engine, headless.
- Evidence: 121 app tests pass; six rule tests (`a_message_notifies_with_its_chat_and_text`,
  `muted_chats_stay_quiet_but_calls_still_ring`, `each_switch_turns_its_kind_off`,
  `the_chat_being_read_is_not_notified_but_a_background_one_is`,
  `hidden_content_shows_no_name_and_no_text`, `sounds_follow_the_setting`) and one on the engine
  (`the_store_s_events_reach_the_notifier`: a message from someone else notifies; the user's own,
  one in a muted chat and one in the chat being read do not; two in one batch both notify; a ring
  does).
- Not verified: a notification on screen from the running app on macOS, Windows and Linux (the
  headless engine does not capture system notifications); the plan's screenshots are still to
  take.

## D-0097 — Prompt 8, milestone 3: push credentials provably in `push` alone; alert rules and monitoring

- Date: 2026-11-18
- Status: accepted (agent, under D-0094's approved plan); report `docs/reports/P08-M3.md`
- Decided by: agent, on the owner-approved plan (D-0094 §6, finding 9; question 4)
- Context: the deployed configuration carried `[common]` only, for every service; push
  credentials had no way onto a host and nothing proved where they were. Every service exports
  metrics, but nothing scraped them or alerted: the "alert on dead letters" of the runbooks had no
  metric behind it either (`QueueStats` was never exported).
- Decision:
  - **Deployment.** `roles/songbird/tasks/push.yml` writes the push service's secrets from SOPS
    (`push_x25519_key`, the push-index and job secrets, its push-database password, and the APNs
    `.p8`, FCM service account and VAPID key for the providers switched on in
    `push_providers`) as files of mode 0400, uid 65532, under `/etc/songbird/secrets/push`, mounted
    read-only into `songbird-push` alone; `push.toml.j2` is the only configuration that names
    them. `deploy/bin/secrets-init` generates the keys and leaves the provider keys `CHANGE_ME`
    (production keys are created straight into SOPS). The data role defines the `push` database
    and its three users (D-0095).
  - **Proof, three ways:** (1) `api`, `delivery`, `worker` and `calls` refuse a provider section
    or a push key in their configuration (tests in each); (2) `cargo xtask secret-scope` (in
    `ci fast`) fails if any file in `deploy/` or `config/` other than the push task and
    `secrets-init` names a push credential, or mounts the secrets directory outside the push
    container's own line (the data host may name the push database user's password, which it must
    define); (3) after every rollout, `verify-push-credentials.yml` inspects every container on the
    host: only `songbird-push` mounts the directory, no environment names a push credential, the
    files are 0400 and the push uid's.
  - **Alerts.** `deploy/monitoring/rules/songbird.yml`: `JobsDeadLettered`, `PushProviderDown`
    (retries and no sends for 10 minutes), `PushPermanentFailures`, `PushRingsTooLate`,
    `PushRegistrationsUnopenable`, `WakeUpsDropped`, `RegistryBusy`, `ServiceDown`; each names its
    runbook; unit-tested with `promtool test rules` in the CI `iac` job (image pinned by digest).
    New process-wide counters `songbird_jobs_dead_lettered_total` and `songbird_jobs_retried_total`
    (the D-0093 pattern), exported by `push` and `worker`.
  - **Monitoring.** A `monitoring` role on the bastion: Prometheus v3.5.0 and Alertmanager v0.28.1
    (pinned by digest), loopback only (reached over the operators' SSH tunnel), 30 days of
    retention, scraping every service's admin port over the private network (already open to
    `private_cidr`). The receiver is the owner's choice (email through an SMTP relay, or a webhook
    for ntfy or Matrix); until set, alerts show in Alertmanager's UI only.
- Evidence: `secret_scope` tests (the repository passes; a credential named elsewhere and the
  directory mounted into another container both fail); four configuration tests;
  `promtool test rules` SUCCESS (8 rules, 4 test groups); `deploy/bin/validate-iac ansible`
  (syntax and lint) passes in a Python 3.12 container with the pinned requirements.
- Consequences: the other services' deployed configuration is still `[common]` only (a gap
  older than Prompt 8, recorded for Prompt 13); the alert receiver waits for the owner.

## D-0096 — Prompt 8, milestone 2: outages and numbers; one reader connection per job stream

- Date: 2026-11-18
- Status: accepted (agent, under D-0094); report `docs/reports/P08-M2.md`
- Decided by: agent
- Context: the prompt asks for pushes per second, p99 from job to provider, and an outage
  simulation proving messages stay safe and pushes resume.
- Finding, and fix: the first measurement gave **~850 pushes/s**. Each part alone was fast (queue
  read and finish ~38,000 jobs/s, direct APNs sends ~38,000/s), the consume loop with no provider
  ~800/s. Cause: `Queue` had **one reader connection** for every stream; Valkey runs a
  connection's commands in order, so the ring consumer's `XREADGROUP BLOCK 250` on an empty
  `j:ring` held every `j:push` read for up to 250 ms (256 jobs a round ≈ 1,000/s). The worker had
  the same flaw since D-0036 (its cleanup reads behind its deletion reads). Now one reader
  connection per stream, opened at its first read: the consume loop went from ~800 to ~34,000
  jobs/s with no provider.
- Evidence (Apple M5 Pro, 18 cores, 48 GiB, macOS 27.2.1; compose SurrealDB v4.0.1, valkey-jobs;
  release build; mock APNs over TLS and HTTP/2 on loopback, 4 connections; consumer batch 256,
  concurrency 256; `services/push/tests/outage_live.rs` `m2_numbers`):
  - a burst of 20,000 wake-ups: **9,800 to 28,600 pushes/s** over 5 runs; the spread follows the
    local SurrealDB's load (one token lookup per job; the server held many test databases);
    enqueue→provider p99 0.51 to 1.5 s, which is the burst queueing behind itself;
  - steady 1,000 wake-ups/s, one job at a time: **enqueue→provider p50 1.3 to 1.9 ms, p99 6.5 to
    11 ms**, max 26 to 37 ms (2 runs).
  - Outages (all pass): FCM 503 for 3 s (67 requests refused thanks to the breaker; all 200
    devices woken 2.0 s after recovery); APNs black-holed (accepts, never answers; 300 ms
    timeout; breaker open; all woken after recovery); `retry-after: 1` honoured (retry ≥ 0.95 s
    later); `push` crashed mid-burst (its runtime dropped with jobs in hand): every one of 300
    devices woken after reclaim, 64 twice, nothing dead-lettered. End to end
    (`gate_m5::an_offline_device_receives_a_push_end_to_end`): APNs down while Bob writes to
    Alice's offline phone, the three messages wait in her mailbox, the wake-up goes out once APNs
    is back, she reads them in order.
- Consequences: production numbers wait for the production host class (with the D-0043 soak at
  the end of the project); the mock records requests with their arrival time
  (`RecordedRequest::at`) and counts them cheaply (`request_count`).

## D-0095 — Prompt 8, milestone 1: rings on their own stream, trailing wake-ups, `SILENT` sends, push tokens in their own database

- Date: 2026-11-18
- Status: accepted (agent, under D-0094); its threat-model §1 rows **approved by the owner on
  2026-11-18** with the Prompt 8 gate; report `docs/reports/P08-M1.md`
- Decided by: agent, on the owner-approved plan (D-0094 questions 1 and 3, findings 1 and 2)
- Decision:
  - **Rings.** `Work::Ring { device, until_ms }` on `j:ring` (sealed like every job; the push kind's
    old call flag retired and refused), a consumer of its own in `push` (`ring_concurrency`), never
    debounced. `api` gives a ring 30 s (`RING_LIFE_MS`; the offer expires after 60 s); `push` drops
    a ring past its deadline, retries one only while it can still ring in time, and never
    dead-letters one (`push_rings_expired`). On FCM and Web Push a ring is the same message as any
    wake-up; on APNs it is the `VoIP` push it was (expiry 0, empty payload).
  - **Coalescing, leading and trailing.** `crates/send` (`Coalescer`, pure) and `push`
    (`Debounce` → `Admit::{Now, Defer, Drop}`): the first wake-up in a window goes at once; any
    later one schedules a single wake-up at the window's end (`push` returns the job to the queue
    for the rest of the window). A burst is at most two identical pushes and the last message
    always has a wake-up after it.
  - **`SILENT` (`0x80`) on `Send`** (WebSocket and `PUT /v1/messages`, one encoding): stored and
    delivered as usual, no wake-up (`routes_silent`). With it, every bit of the flags byte is
    assigned: a future flag needs a new block. Test vector in `crates/proto/tests/vectors.rs`,
    PROTOCOL §1.
  - **Push tokens in their own database** (`songbird_accounts::PushStore`): table `push_token` as
    before, moved out of the registry; `api` (register, remove, GDPR export), `worker` (delete
    with devices and accounts, verify) and `push` (read, delete) each connect with
    `[<service>.push_tokens]`, required in staging and production with TLS, its own user and its
    own database; development uses `PushStore::beside` (`<registry>_push`). `push` no longer
    connects to the registry. `api` moves rows a registry still holds once at start
    (`move_from_registry`: never over a newer registration). `Remnants` lost `push_tokens`; the
    worker checks the store itself.
  - **Mocks:** `Behaviour::Hang` (accepts, never answers), `Behaviour::Reset` (stream reset), and
    `outage`/`recover` (a behaviour for every unscripted request).
- Evidence: unit and property tests (`a_burst_is_one_leading_and_one_trailing_wake_up`,
  `no_request_is_left_without_a_later_push`, `every_wake_up_has_a_job_at_or_after_it`,
  `the_retired_call_flag_no_longer_opens`, the `SILENT` vector and flag rules); live:
  `offline_devices_get_one_constant_wake_up` (leading and trailing pushes byte-identical; rings
  to the VoIP token with expiry 0; rings on FCM and Web Push equal to wake-ups; a late ring
  dropped; **a ring reaches APNs in 52 ms behind 10,000 queued wake-ups**, 9,984 still queued),
  `a_silent_send_is_stored_and_delivered_but_wakes_nobody`,
  `push_registrations_live_apart_and_old_rows_move_once`, the provider tests for hanging and reset
  requests and a black-holed APNs opening and closing its breaker.
- Consequences: a client must set `SILENT` on receipts and sync messages (app-core, A2); three
  threat-model §1 rows for the owner.

## D-0094 — Prompt 8: the plan, and the owner's decisions it needs

- Date: 2026-11-18
- Status: accepted (owner, 2026-11-18, "Approve all": every recommendation)
- Decided by: owner, on the agent's plan `docs/reports/P08-plan.md`
- Context: Prompt 2, milestone 5 (D-0036) already built `services/push` and
  `crates/push-providers`: sealed jobs, sealed and keyed-hashed tokens, APNs (alert and VoIP), FCM
  HTTP v1, Web Push with RFC 8291 and VAPID, collapse IDs, a breaker per provider, pooled HTTP/2,
  dead letters. Prompt 8 closes the gaps the plan lists:
  - calls queue behind message wake-ups on one stream;
  - the leading-edge debounce can leave a stored message without a wake-up;
  - every stored envelope wakes the device, receipts included;
  - mute on iOS needs Apple's filtering entitlement;
  - tokens sit in the registry's database;
  - nothing alerts on dead letters;
  - nothing deploys or proves where the push credentials are;
  - no numbers or outage simulation exist;
  - the NSH app cannot receive remote pushes as packaged (NSH 0.6 has local notifications only);
  - desktop has no notifications while the window is closed.
- Options considered and evidence: in the plan ("What Prompt 8 starts from", "Findings").
- Decisions asked of the owner (recommendations first):
  1. an `urgent` flag on sends, so receipts and sync wake nobody (one bit per send, never stored);
  2. register the bundle IDs `chat.songbird.app`, `chat.songbird.app.notify` and the App Group,
     then request `com.apple.developer.usernotifications.filtering` (the account is an Individual
     enrolment: the owner's name goes on the app);
  3. a SurrealDB database of its own for push tokens, a credential per service, left out of
     backups;
  4. Prometheus and Alertmanager on the bastion with CI-tested rules, and where alerts go;
  5. the app embedded in Songbird's own Xcode and Gradle hosts (`apps/ios`, `apps/android`) for the
     notification extension, PushKit with CallKit, FCM, UnifiedPush and ConnectionService; the
     Android app registered in Firebase `songbird-6fab1`.
- Agent decisions, unless the owner objects:
  - `j:push-call` with a 30 s life;
  - leading and trailing coalescing;
  - call pushes identical to message pushes on FCM and Web Push;
  - the debounce stays per process;
  - two new mock behaviours;
  - three checks that prove the credentials are only in `push`;
  - desktop uses no push service (no APNs on macOS, no WNS on Windows): the app stays connected
    in the tray and notifies locally, through NSH 0.6's tray, hidden window, login item and
    notifications; Linux UnifiedPush is future work;
  - real-provider tests read key paths from the environment and skip without them;
  - one branch and one PR for every milestone.
- Consequences: M1 starts. M4 and M5 also wait for the owner's Apple and Firebase steps; M3
  leaves the alert receiver to configure until the owner chooses it. Production provider keys are created at deployment, straight
  into SOPS.

## D-0093 — Registry write conflicts: jittered retries within a time budget, then `Busy`

- Date: 2026-11-18
- Status: accepted
- Decided by: agent (root-cause fix of a CI flake; the owner asked for no retries hiding faults and
  no weakened assertions)
- Context: `racing_token_requests_never_exceed_the_device_limit` (40 concurrent
  `create_link_token` over eight connections, limit 6) failed in CI runs 43753509213 and
  44192622152 with `surrealdb statement failed (TransactionConflict)`. Every registry transaction
  that loses a SurrealDB write conflict was retried **at most 8 times with a fixed backoff**
  (4, 8, 16, 32, 64, 128, 128, 128 ms: about 0.5 s), copied into nine loops. The failing request
  lost 9 times in a row.
- Why a call can lose more often than its competitors commit (source of SurrealKV 1.2.0, the
  version SurrealDB v4.0.1's `Cargo.lock` pins, crate checksum `bb696686…f8264e` verified):
  - At commit, `ring::pipeline::validate` checks each written key (and locked read) against every
    commit entry with a lower ring sequence that wrote it and that the transaction's snapshot
    does not see (`ring::index::WriteIndex::conflicts`). An entry is ignored only once it has
    **aborted** or is visible to the snapshot (`CommitEntry::is_ignorable_at`): entries **in
    flight** (still validating; they may yet abort) and **accepted but not yet durable** (waiting
    for the group commit's fsync, `sync=every`) count as conflicts.
  - So a transaction can lose to another loser, and a retry that starts while the winner waits
    for its fsync takes a snapshot that still does not see it and loses to it again. Losses per
    call grow with commit latency (disk, CPU), not with the number of winners.
  - The same rule is what keeps limits exact: two racing grants both write the account row
    (`dgen`), so the later to claim a sequence finds the earlier one (in flight, accepted or
    committed after its snapshot) and aborts. It may abort both, never admit both.
- Evidence (Apple M5 Pro, macOS 27.2.1; compose SurrealDB v4.0.1 on SurrealKV `sync=every` under
  podman; a temporary probe, not committed):
  - Refused requests write nothing: after the race the account's `dgen` grew by exactly 5 (the
    grants); the 35 refusals (`THROW` in the transaction) cancel and never reach the commit ring.
  - With the VM's CPUs saturated (32 busy loops), calls lost **6** times against 5 winners;
    unloaded, the old code lost at most 4. CI's slower runner reached 9.
  - Per-call latency to an answer under that load (80 races, 3,200 calls): slowest 337 ms with a
    4 s budget, 506 ms with the final 1.5 s budget; never `Busy`.
- Decision:
  - One `Backoff` for every registry retry loop (`crates/accounts/src/lib.rs`): **full jitter**
    (a uniform wait up to a cap of 2 ms doubling to 128 ms), **at most 20 attempts and 1.5 s**
    (about 4.5 times the slowest call measured under CPU starvation, 3 times what CI ran out of).
    A smaller budget bounds the extra load retries put on SurrealDB under contention.
  - When the budget is spent the call answers **`RegistryError::Busy`** instead of a raw
    database error: nothing was written and the caller may retry. The API already answers every
    registry database failure with 503, so clients see no change.
  - **Degraded mode made explicit** (invariant 8): `songbird_registry_conflict_retries_total`
    and `songbird_registry_busy_total` (process-wide counters, no labels) on `api`, `worker`,
    `push` and `delivery`, through a new `Metrics::register_counter_fn` (names checked against
    the redaction rules like any other); a warning log without identifiers on each `Busy`; the
    runbook "Registry busy" in `docs/RUNBOOKS/jobs-push-api-worker.md`.
  - Rejected: mapping the first conflict to an API error (pushes a normal outcome of optimistic
    concurrency onto clients, who would retry less well); loosening the test (it must keep
    asserting exactly 5 grants and no other error); serialising per account in the process (does
    not hold across `api` instances); reordering the account-row write after the checks (measured
    to change nothing: refused transactions never commit).
- Evidence for the fix: unit tests `backoff_tests` (caps; attempt limit; time limit; ends in
  `Busy` within the budget plus one wait, counted) and the telemetry test for counters read at
  scrape; the `devices_live` suite 60 of 60 runs; the whole `songbird-accounts` crate 10 of 10
  runs with the VM's CPUs saturated; 80 starved races all granted exactly 5.
- Consequences: a call under heavy contention takes at most ~1.6 s before `Busy` (was ~0.5 s
  before an error). The per-account throttles in `api` (for example `tokens_per_hour`,
  `token_burst` for link tokens) keep one account from reaching this in production. The
  mailbox's own retry loops (D-0027) are unchanged. Revisit the budget if
  `songbird_registry_busy_total` moves in production, or when the registry moves to TiKV.

## D-0092 — The app UI (A1–A15) on NSH in Rust, over a mocked app-core, with a first real-backend slice

- Date: 2026-11-17
- Status: proposed (waiting for the owner, with the A1 design gate)
- Decided by: agent (owner's request: "build the whole NSH app in one shot … what is not implemented just mock it")
- Context: the app prompt set (A0–A15) needs a UI before app-core (A2) exists. The owner asked for every
  screen now, mocked where needed, premium in look, and connected to the backend where it already can be.
- Options considered: NSH TSX vs NSH Rust (A0: "NSH for all UI, written as Rust components"); one shared
  checkout for parallel agents vs isolated APFS clones merged by the lead; wiring the backend through a
  copied `songbird-api` client vs the backend's own small crates.
- Evidence: `apps/ui` builds with `cargo check --all-targets` and no warnings; `cargo test --lib` 93 tests;
  `nsh test Screens.test.tsx --target macos` (and the per-area `Polish_*`/`Screens_*` tests) produce the
  screenshots in `apps/ui/shots/`; `docs/design/tools/contrast.py` reports 0 failing colour pairs in light,
  dark and both high-contrast themes. A cross-check (scratch crate linking `songbird-api`) confirmed the
  server's own code parses the app's request signatures and verifies its registration request
  (PoW, challenge tag, both key signatures).
- Decision:
  1. **NSH 0.5 Rust mode**, `apps/ui` as its own Cargo workspace (`nsh-app-songbird`), NSH crates at the CLI's
     version. Design system in `theme.json` (one token source; light, dark; high contrast and forced
     light/dark built from it at run time, `src/theming.rs`) and an app `ui` layer (`src/ui`) every feature
     composes; Lucide icons (ISC) inline; mock profile photos generated per contact (`ui/portrait.rs`).
     Palette: **Dusk violet** (owner's choice over Ink & Gold, Robin and the first green-teal), so the app keeps
     WhatsApp's familiar structure without its look (green, mint/teal bubbles, beige wallpaper, blue ticks).
  2. **IA**: Chats · Calls · Communities · You (WhatsApp's without Status); phones a native stack over a
     tab bar, wide windows a rail + list pane + detail stack (`src/shell.rs`). Pending owner approval (A1).
  3. **app-core is mocked** in `src/store` (seeded data, timers for ticks, typing and calls). Each mock is
     marked `// mock:` with the real app-core call. No UI copy claims a property the mock lacks.
  4. **Real backend now** (`src/backend`, opt-in under You → Server connection): registration (challenge,
     Argon2id PoW on a blocking thread, Ed25519 identity and device keys, invite), username claim (hash and
     proof only), devices, invites, GIF search, account deletion, and the delivery WebSocket
     (`crates/client`) with live status. Envelopes are counted and **never acknowledged**, so nothing is lost
     before app-core can decrypt them. New dependencies: the backend's own `songbird-types/-proto/-pow/-keys/
     -client` by path (wire formats cannot drift), `aws-lc-rs` (as the workspace), `serde_json` (theme
     variants, JSON answers). Not `songbird-api` (a service crate with database clients).
  5. **Invite codes and usernames follow the server**: 24 Crockford symbols; usernames 3–32, case kept as
     typed, unique case-insensitively (PROTOCOL.md §3).
- Consequences: device keys live in NSH app storage in development (marked mock); they move to the Secure
  Enclave / Android Keystore with app-core. Message content, profiles, groups (MLS), attachments, calls
  media, backups and settings sync stay mocked until A2 and Prompts 8–11. `scripts/dev-app-backend.sh`
  runs api and delivery against the compose stores for the app; on the agent's macOS host Podman's port
  forwarding was too slow for SurrealDB (13 s per WebSocket upgrade), so registration was verified against
  the server's code rather than a running server. Revisit: the A1 gate (design, IA, brand, usability
  tests), the native modules NSH lacks (`apps/ui/DESKTOP_GAPS.md`), and libsignal's licence for app-core
  (D-0047).

## D-0091 — Prompt 7: the security review's fixes

- Date: 2026-11-17
- Status: accepted; part of the Prompt 7 PR (report `P07-gate.md`, "Security review"); approved by the owner with the gate on 2026-11-17
- Decided by: agent, on an independent read-only review of the whole Prompt 7 diff (a separate
  agent given the code and documents, not the reports' conclusions)
- Context: the review found one high, four medium and seven low findings, and three for
  information.
- Decision:
  1. **A removed member could rejoin with a token it still held** (high). LiveKit does not revoke
     tokens on `RemoveParticipant`, and refreshes connected participants' tokens itself. The
     reconcile now writes the removed identities to the room's **deny set** (`cl:x:`, pseudonyms
     only, the call's life) before disconnecting them; the `calls` service disconnects any denied
     identity again on its `participant_joined` webhook. Test: the group gate test reconnects Bob
     with his old token and shows him cut off. The MLS keys already denied him the media.
  2. **The group-call claim could split a group across two rooms** (medium). The call's record is
     written before the pointer is claimed; a pointer younger than 15 s is trusted without asking
     LiveKit; pointers are released by compare-and-delete (Lua); each join refreshes a live call's
     records, so a call longer than a day keeps its pointer.
  3. **A stranger's call to an open account sent a `VoIP` push** (medium), which rings on iOS.
     Only a caller presenting the access key causes wake-ups now, and a (caller, callee) budget
     (20 an hour, burst 6) stops one caller spending a callee's whole wake budget. The block check
     for open accounts became unnecessary and was removed.
  4. **One device could fill a link's lobby, and declines kept their places** (medium). One place
     per device (asking again returns it), declines delete at once, and the add and decide steps
     are single Lua scripts (no lobby recreated without a TTL after a revoke).
  5. **Missing budgets** (medium): group joins and every link ticket now spend the ticket budget;
     every link request spends the poll budget first, whatever it claims to be.
  6. Low: read-only listeners no longer get `can_publish_data`; ringing is capped at 2 minutes
     from now even if the sender's clock claims the future; a webhook whose cleanup failed is
     unmarked so LiveKit's retry runs it; a link revoked while its room was being opened gets the
     room closed again; the reconcile tries three times and counts failures
     (`api_call_reconcile_failed`, runbook).
  7. Deployment: the room-service tunnel admits only the edge hosts' `api.<fqdn>` certificates;
     the firewall opens 7880 to edge hosts and LiveKit's Valkey to calls hosts only; LiveKit runs
     with every capability dropped but `NET_BIND_SERVICE`; TURN refuses to relay to private,
     loopback, link-local and CGNAT ranges (`deny_peer_cidrs`).
- Not changed, recorded:
  - The public signalling front also forwards LiveKit's room-service API. Every call to it needs
    a token signed with the LiveKit secret (LiveKit's design; its cloud exposes the same); the
    private tunnel is defence in depth for `api`'s path, not the only guard.
  - Valkey's password is on its command line, as for `valkey-hot` and `valkey-jobs` (D-0034);
    containers on the host see it, nobody else. Revisit for every Valkey together.
  - Lobby cards are not signed: apps show a joiner as unverified until the Signal session and,
    for strangers, the safety numbers (PROTOCOL §8.7).
  - 1:1 audio calls may turn the camera on (WhatsApp does); only group audio calls are
    microphone-only, for their larger cap.
- Consequences: one more threat-model §1 row (the deny set); PROTOCOL §8.6–§8.8 updated.

## D-0090 — Prompt 7, milestone 5: per-host capacity, bandwidth per mode, and the caps kept

- Date: 2026-11-17
- Status: accepted by the agent; part of the Prompt 7 PR, approved by the owner with the gate on 2026-11-17
- Decided by: agent, within the plan the owner approved (D-0085 §3: the caps may move with the
  numbers)
- Context: the prompt asks for LiveKit's load tester over rooms × participants, CPU and bandwidth
  per participant, behaviour under loss and latency, bandwidth per low-data mode, and a sizing
  table.
- Evidence: P07-M5 (eight runs on a LiveKit container capped at 4 CPUs; `lk` v2.19.2).
- Decision:
  1. **The caps stay at 32 (video) and 128 (audio-only).** A full 32-person video room used 0.29
     cores and 71 Mbit/s; a 128-person audio room 1.07 cores and 356 MiB: both fit a 4-vCPU host
     several times over. Larger caps would be bandwidth for people, not for the SFU; the owner's
     WhatsApp-parity choice holds.
  2. **Low-data mode** (PROTOCOL §8.9) costs a receiver about 0.15 Mbit/s per camera instead of
     0.6–0.9 Mbit/s, about 4× less, and halves the SFU's CPU.
  3. **Sizing:** about 170 concurrent 1:1 video calls, 350 low-data, 900 audio, 9 full video rooms
     or 2 full audio rooms per 4-vCPU host, at 70 % CPU and 700 Mbit/s; two calls hosts for the
     beta.
- Consequences: re-run the load tests from a separate host against the production `calls` class
  before launch, and replace the table with those numbers.

## D-0089 — Prompt 7, milestone 4: LiveKit on its own Valkey, TURN/TLS on a second address, an E2EE harness outside the workspace

- Date: 2026-11-17
- Status: accepted by the agent; part of the Prompt 7 PR, approved by the owner with the gate on 2026-11-17
- Decided by: agent, within the plan the owner approved (D-0085 §4)
- Context: the prompt asks for a multi-node LiveKit through its Redis-protocol store (Valkey
  compatibility verified), TURN over TLS on 443, recording and egress disabled, and a harness on
  LiveKit's Rust SDK with E2EE that proves calls connect, wrong keys fail and keys rotate.
- Evidence: P07-M4 (two nodes on Valkey 9.1.3; the harness output); LiveKit `v1.13.11` source
  for `turn.bind_addresses`, `redis.tls` and `webhook.filter_params`.
- Decision:
  1. LiveKit listens on loopback; apps reach signalling through a TLS front on the public address
     (443, or 8443 beside the edge role), `api` reaches the room service through a mutual-TLS
     tunnel on the private address.
  2. A dedicated Valkey on the first calls host, mutual TLS, no persistence (routing only).
  3. TURN/TLS on 443 and TURN/UDP on 3478 of a floating IPv4 per calls host; 5349 on the public
     address where there is no second one.
  4. `auto_create: false`; webhooks to the local `calls` for six events only.
  5. `tools/calls-harness` outside the workspace (`+crt-static`, its own lock file), run before
     releases.
- Consequences: two new secrets (`livekit_valkey_password`, `calls_secret`), one new certificate
  component (`valkey-livekit`), a floating IP per calls host; public certificates and DNS for
  `calls_domain` and `turn_domain` wait for the owner's domain choice.

## D-0088 — Prompt 7, milestone 3: call links with no account, lobbies bound to a device, webhooks once

- Date: 2026-11-17
- Status: accepted by the agent; part of the Prompt 7 PR, approved by the owner with the gate on 2026-11-17
- Decided by: agent, within the plan the owner approved (D-0085)
- Context: the prompt asks for call links as random secrets stored as hashes, with expiry and an
  optional lobby where an admin admits people, and for signature-verified LiveKit webhooks used
  only for cleanup and capacity metrics.
- Options considered:
  - **Link storage**: `valkey-hot` (no persistence: links would vanish on restart) or SurrealDB.
    Chosen: SurrealDB for links (days), `valkey-hot` for lobbies (minutes).
  - **Who is admin**: the creating account (the server learns who made which link) or a token
    (anonymous, like packs, D-0079 §3). Chosen: a token; account deletion cannot find links, which
    expire within 30 days.
  - **Lobby redemption**: by handle alone (an admin who sees handles could redeem one for another
    device) or bound to the waiting device's keyed tag. Chosen: bound.
  - **Webhook metrics**: gauges (go negative after a restart) or counters. Chosen: counters.
  - **Room creation on join**: LiveKit's default `auto_create: true` lets a token for a finished
    room recreate it without our caps. Chosen: `auto_create: false`; liveness by `ListRooms`.
- Evidence: P07-M3 (live tests, a real LiveKit webhook replayed through the receiver).
- Decision: PROTOCOL §8.7, §8.8; links default to a day, at most 30 days; lobbies 64 people, 10
  minutes; webhooks within 5 minutes, once per event ID (an hour).
- Consequences: three threat-model §1 rows for approval (call links, lobbies, webhook marks);
  every LiveKit configuration gets `auto_create: false` and a webhook to its local `calls` (M4).

## D-0087 — Prompt 7, milestone 2: tickets with the least grants, pseudonyms per room, removal by reconcile

- Date: 2026-11-17
- Status: accepted by the agent; part of the Prompt 7 PR, approved by the owner with the gate on 2026-11-17
- Decided by: agent, within the plan the owner approved (D-0085)
- Context: `api` must admit only the caller and the callee's devices to a 1:1 call, only the
  current roster to a group call, and drop a removed member mid-call; LiveKit's state should
  reveal as little as possible.
- Options considered:
  - **Where calls are authorized**: in `api` (it holds the registry, the directory snapshot and
    device authentication) through the `songbird-calls` library, or in the `calls` service
    behind an internal RPC. Chosen: `api`, in process; the LiveKit secret lives in both. A second
    hop would add latency to ringing and a new internal protocol for no separation that matters:
    `api` already holds every other user-facing secret.
  - **Participant identity**: the device ID (links everything), a random per-join ID (needs a
    table to remove a device later), or `HMAC(k, room ‖ device)` (stable in a room, unlinkable
    across rooms, recomputable). Chosen: the HMAC, 16 bytes in hex.
  - **Removal mid-call**: a table of who joined (more metadata), or reconcile the room against the
    roster after each commit. Chosen: reconcile.
  - **Dependencies**: `livekit-api` with `access-token` and `webhooks` only (`livekit-token`,
    `jsonwebtoken` with an HMAC-only provider, `livekit-protocol`, `pbjson-types`); the
    `services` feature would bring `reqwest` and rustls on `ring`. About 110 crates in its tree,
    almost all already in the workspace; recorded for `cargo vet`.
- Evidence: P07-M2 (live tests against LiveKit `v1.13.11`; unit tests).
- Decision: PROTOCOL §8.6; `[api.calls]` required when deployed; tokens 2 minutes; budgets 60
  calls an hour per account, 60 wake-ups an hour per receiving account, 600 tickets an hour per
  device.
- Consequences: five threat-model §1 rows for approval (live 1:1 call, live group call,
  LiveKit's state, call budgets, the LiveKit secret). M3 deletes records when LiveKit reports a
  room finished.

## D-0086 — Prompt 7, milestone 1: per-sender call keys from Signal and MLS; Signal-style link keys

- Date: 2026-11-17
- Status: accepted by the agent; part of the Prompt 7 PR, approved by the owner with the gate on 2026-11-17
- Decided by: agent, within the plan the owner approved (D-0085)
- Context: LiveKit's E2EE takes a key per participant identity and key index (a ring of 16) and
  derives its frame keys from it; the prompt asks for 1:1 keys from the Signal session and group
  keys from the MLS exporter per epoch, rotated on every membership change, with test vectors.
- Options considered:
  - **one shared key per epoch** (LiveKit's "shared key" mode) versus **a key per sender derived
    from the epoch secret and the identity**. The frame cryptor's IV is SSRC, timestamp and a
    counter; with one key for everyone, two senders whose SSRCs collide reuse IVs under AES-GCM.
    Per-sender keys cost one HKDF per participant per epoch and remove the risk. Chosen.
  - **when to switch sending after a commit**: at once (receivers may not have the key yet, so
    frames drop) or after a delay (a removed device decrypts a little longer). Chosen: install at
    once, send with the new index 1 second later; the server's removal from the SFU (M2) closes
    that second.
  - **link calls**: Signal's design (the owner's choice); cards with account, device, identity
    and an optional name, sealed under a key from the link's root with ChaCha20-Poly1305 (the
    cipher already used for content-adjacent sealing in this crate's attachment suite 1), 512 bytes
    at most.
- Evidence: P07-M1 (tests, vectors, independent Node.js check, protox check, OpenMLS test).
- Decision: PROTOCOL §8.1 to §8.5 as written; `songbird_content::call` is the reference.
- Consequences: apps hand LiveKit sender keys, never a shared key; a group call's keys follow the
  MLS epoch; the server stores only `SHA-256` of a link ID (M3). Revisit if LiveKit adds SFrame
  with its own key schedule.

## D-0085 — Prompt 7: the plan, and the owner's decisions it needs

- Date: 2026-11-17
- Status: accepted (owner, 2026-11-17, every recommendation)
- Decided by: owner, on the agent's plan `docs/reports/P07-plan.md`
- Context: `services/calls` is empty; LiveKit `v1.13.11` runs in compose and Ansible with no
  store, TURN/TLS 443 or webhooks. Prompt 5's roster and `call` role exist; Prompt 3's access key
  proves contacts; the `VoIP` push path exists but nothing uses it.
- Options considered and evidence: in the plan ("Findings").
- Decisions (the agent's recommendations, all accepted by the owner):
  1. A 1:1 call names the callee and carries the contact proof (or the callee is open); the two
     accounts stay in `valkey-hot` for the call's life only (at most 24 h), never in SurrealDB or
     logs; the server may queue `VoIP` and high-priority wake-ups for it.
  2. Call links use Signal's design: identities exchanged over the link's encrypted channel,
     per-sender keys over Signal sessions, rotated on every join and leave; joining needs an
     account.
  3. Caps: 32 participants in a video call, 128 audio-only; configurable.
  4. LiveKit gets a dedicated Valkey on the calls hosts, and each calls host a second public IPv4
     for TURN/TLS on 443.
  5. Agent decisions, not objected to: `livekit-api` for tokens and webhooks only, with Songbird's
     own Twirp client on aws-lc-rs; the E2EE harness outside the workspace; LiveKit's `lk` CLI as
     the load tester; tokens valid 2 minutes.
  6. One branch and one PR for every milestone (the owner, 2026-11-17).
- Consequences: who calls whom becomes server-visible for the call's life (a threat-model row for
  approval with M2); the `turn.` name under `songbird.chat` and the second IPv4 are the owner's
  before deployment; M1 starts.

## D-0084 — Prompt 6: the security review's fixes

- Date: 2026-11-17
- Status: accepted; part of the Prompt 6 PR (report `P06-gate.md`, "Security review")
- Decided by: agent, on an independent read-only review of the whole Prompt 6 diff. The
  reviewer was a separate agent, given the code and documents, not the reports' conclusions.
- Context: the review found no high-severity issue. It found three medium findings, four low
  and two for information.
- Decision:
  1. **One recipient could confirm every fetch and delete a file early** (medium).
     Confirmations need no account, so a recipient holding the object ID could send N of them.
     - Each source now counts once per object: an IPv4 address, or an IPv6 /64. The record is
       keyed in `valkey-hot` for the attachment's lifetime.
     - Recipients sharing an address count as one. Their file is then kept until 30 days, which
       is the safe direction.
     - Per-device receipts were rejected: a group message is one MLS ciphertext for every
       member, so it cannot carry a receipt per device.
     - Test: `fetches_are_confirmed_and_the_last_one_deletes` (sources 127.0.0.1 and
       127.0.0.2; three confirmations from one source count once).
  2. **A retried completion could delete a completed attachment's object** (medium).
     - `Registry::finish_upload` returns completed, already an attachment, or no live grant.
       Only the last deletes what was stored.
     - A grant must also be unexpired to complete, so the worker's sweep of expired grants
       cannot race a late completion.
     - Test: `resumable_grants_record_one_upload_and_slide_to_a_deadline`.
  3. **The abandoned-upload sweep saw only the first 1,000 uploads** (medium).
     `list_multipart_uploads` now pages with `NextKeyMarker` and `NextUploadIdMarker`, up to
     100 pages. Tested in `multipart_documents`.
  4. **Unauthenticated GIF file requests could open the search breaker** (low/medium).
     - File fetches no longer move the breaker, have their own provider budget (`m:gm`), and
       run at most 32 at a time per node.
     - Searches count only transport errors, timeouts, 5xx and 429.
     - Test: the live GIF test fetches a removed GIF eight times, then searches successfully.
  5. **Part rewrites were not bounded** (low). Each grant allows at most 2 × parts + 8 part
     writes, and each pack 2 × objects + 8, counted with compare-and-set before writing.
     Retries pass; endless rewrites get 409. Tests: `parts_can_be_retried_but_not_rewritten_forever`
     and the pack test.
  6. **A pack upload racing a deletion or expiry left an orphan** (low). After writing, the
     upload checks that the pack still exists and deletes the object if it does not. A pack
     completed meanwhile keeps the object: that race is the creator's own, and deleting would
     break a finished pack.
  7. **A signed URL could be replayed without limit for 10 minutes** (low). The media path now
     has a per-IP-range budget: 36,000 an hour, burst 3,600, enough for a player's range
     requests.
  8. **`[api.media]` was not required when deployed** (low). It is now required in staging and
     production. Without it there are no budgets, downloads, packs or GIFs.
  9. **For information:**
     - the GIF base URL's host is now parsed and compared exactly;
     - `part_size` must keep uploads within 1,000 parts, the list the server reads.
- Not changed, recorded: the attachment `digest` commits to the key, not to the ciphertext.
  - Objects are immutable once complete: single-use grants, and pack objects writable only by
    their creator before completion. So no one but the uploader can change content under a
    pointer, and only before anyone could fetch it.
  - A ciphertext hash would cost every app a second pass over every file.
- Consequences: the threat model's §1 download row and §3.23 now say how confirmations count;
  PROTOCOL §7.3 and §7.5 likewise.
- CI (2026-11-17): `cargo audit` began failing on two "unmaintained" notices published that day,
  RUSTSEC-2026-0542 (`humantime`) and RUSTSEC-2026-0543 (`chrono`), both pulled in by the Iggy
  SDK (`iggy_common` 0.12.0, D-0030) and present on `main` before Prompt 6. They are not
  vulnerabilities, and no stable Iggy release drops them. They are ignored in `.cargo/audit.toml`,
  matching cargo-deny's existing `unmaintained = "workspace"`. Revisit with the next Iggy SDK
  release or by 2027-02-16. Replacing the Iggy SDK stays the owner's decision.

## D-0083 — Prompt 6, milestone 4: one anonymous pack service; a GIF proxy that hides who searches

- Date: 2026-11-17
- Status: accepted by the agent under the plan (D-0079 §3 and §4); report `P06-M4.md`. Two
  threat-model §1 rows (pack records; GIF queries): **approved by the owner on 2026-11-17** (the gate).
- Decided by:
  - owner: packs without an account link, deleted by token or after a year unused; GIPHY behind
    `api`;
  - agent: the formats and the mechanisms.
- Context: the prompt asks for:
  - one generic service for sticker packs, chat scenes, sound stickers and emoticon packs, with
    an encrypted manifest and encrypted assets shared by a link carrying the pack key;
  - a GIF search proxy with caching and rate limits that strips addresses and identifiers;
  - no server-side link previews.
- Options considered:
  - **Pack keys.** A random key per asset listed in the manifest, versus keys derived from the
    pack key. Chosen: **derived** (HKDF, info `songbird.v1/pack-object\0` ‖ be16(n)). The
    manifest still lists each asset's commitment, so an asset cannot be swapped.
  - **The manifest's length.** In the link, or a length prefix inside the object. Chosen: **a
    be32 prefix**, with the padding after it checked as zeros. The link stays short.
  - **Upload tracking.** Per-object rows, versus `complete` checking every object in the store.
    Chosen: **the check at `complete`**: creating a pack is rare, and the check needs no state.
  - **GIF requests.** A `GET` with the query in the URL, versus a signed `POST` body. Chosen:
    **`POST`**, so no access log or URL carries a query.
  - **GIF files.** Straight from the provider's CDN, which shows it the app's address, versus
    proxied. Chosen: **proxied**, with MAC-protected tokens and a host allowlist, so the proxy
    never becomes an open proxy.
  - **Outbound HTTP.** A new client dependency, or the pinned hyper, rustls and tokio-rustls,
    plus `webpki-roots` (already in the tree for push). Chosen: the latter, so no new crate.
- Evidence:
  - `songbird-content`:
    - `pack` unit tests: bounds, the length prefix and padding, pinned object keys reproduced
      by Node.js;
    - `a_pack_opens_from_its_link_alone`: a foreign key or slot is refused before any chunk.
  - Live (`media_live`):
    - `packs_are_created_fetched_anonymously_and_deleted_by_token`: creator-only uploads, exact
      sizes, 409 before every object is there, the creator forgotten, anonymous fetches,
      token-only deletion;
    - `the_gif_proxy_hides_who_searches_and_survives_the_provider`: the provider gets exactly
      six query parameters and three headers; files from other hosts are dropped and HTML is
      refused; answer and file caches; a tampered token gets 404; 401 without an account; the
      breaker opens within five failures; the account budget is enforced.
  - Gate (`gate_p06::a_pack_opens_from_its_link_and_expires_when_unused`): a real encrypted
    pack, opened from its link alone; gone a year after its last fetch; an unfinished one gone
    after a day.
  - Fuzz targets `pack_manifest` and `gif_proxy` (built; they run in the gate's batch).
- Decision: as PROTOCOL §7.4 and §7.5. GIF defaults:
  - 300 searches an hour per account, burst 60;
  - 50 provider requests a second across the cluster;
  - answers cached 10 minutes, files a day (256 MiB);
  - files at most 8 MiB;
  - a 5 s timeout, and a breaker that opens for 30 s after 5 failures.
- Consequences:
  - Packs need no account at all once complete. A deleted account's packs live until their year
    ends, as the owner chose.
  - GIPHY's key and terms are the owner's before production. `[api.media.gifs]` refuses to start
    without a key.
  - A switch to Klipy is a `Provider` adapter and a configuration change (runbook
    `media.md`).
  - Revisit: a shared cache across nodes, if GIF traffic grows. Each node's in-memory cache is
    enough at beta scale.

## D-0082 — Prompt 6, milestone 3: downloads by capability through short-lived signed URLs, explicit fetch confirmation, no caching proxy

- Date: 2026-11-17
- Status: accepted by the agent under the plan (D-0079 §1 and §5); report `P06-M3.md`. The
  threat-model §1 row (downloads by capability, IP-range throttle records): **approved by the owner
  on 2026-11-17** (the gate).
- Decided by: owner (no device authentication on downloads, D-0079 §1); agent (the URL design,
  the confirmation, and the proxy by measurement)
- Context: the prompt asks for:
  - unguessable object IDs with short-lived signed URLs;
  - HTTP range requests;
  - deletion when every recipient device has fetched an attachment, or after 30 days;
  - a caching proxy if benchmarks justify one.

  Prompt 2 served whole objects to signed device requests, and counted a fetch when the last
  byte went out.
- Options considered:
  - **URLs.** S3 presigned URLs, which would expose RustFS (loopback-only, D-0035), versus
    Songbird's own HMAC URLs served by `api`. Chosen: Songbird's own. The URL carries the
    expiry and the size, so a range request costs one MAC check and no database read.
  - **Counting.** At the last byte (Prompt 2) versus an explicit confirmation. Chosen:
    explicit. With ranges, the last byte says nothing (players read the end of an MP4 first),
    and a device should confirm only once it has verified the whole file.
  - **Proxy.** A caching proxy in front of RustFS, or not.
- Evidence:
  - `gate_p06::media_load`: release build, same machine and stack as D-0081. p50 / p99:

    | Measurement | Result |
    | --- | --- |
    | 1 MiB, one at a time | grant 4.6 ms; PUT through `api` 58 ms; PUT straight to RustFS 53 ms. Uploads are RustFS's write latency in this VM |
    | 1 MiB at concurrency 1 | upload (grant + PUT) 64 / 75 ms; download (redirect + GET) 5.0 / 9.1 ms; 36 MB/s each way |
    | 1 MiB at concurrency 16 | upload 44 / 125 ms; download 9.2 / 13.9 ms; 486 MB/s each way |
    | 1 MiB at concurrency 64 | upload 136 / 187 ms; download 44 / 56 ms; 684 MB/s each way |
    | 1 MiB GET at 32 in flight | straight from RustFS 9.1 / 12.1 ms; through `api`'s signed URL 21.8 / 31.3 ms |
    | 64 MiB | upload in parallel parts 277 MB/s; download 775 MB/s |
    | 128 KiB ranges at random offsets, 8 in flight | 4.0 / 5.6 ms |

  - Tests:
    - `media_live::downloads_need_no_account_and_serve_ranges`: unsigned requests; 303; whole
      file and five kinds of range; 416; ignored ranges; tampered expiry, size, MAC and object,
      an expired URL and one dated too far ahead all refused; unknown IDs.
    - `media_live::fetches_are_confirmed_and_the_last_one_deletes`, including the IP-range
      budget.
    - `gate_p06`: a real encrypted file through parallel parts; a seek decrypted chunk by
      chunk; two devices decrypt and confirm, and the last deletes (worker job); 30 days; the
      abort of an abandoned upload.
    - Unit tests for ranges and URLs; fuzz target `media_url`.
- Decision:
  - **Downloads.**
    - `GET /v1/attachments/<id>` takes no account and answers 303 to
      `/v1/media/<id>?e&z&s`: HMAC-SHA256, truncated to 16 bytes, under a key derived from the
      media secret, valid 10 minutes.
    - The media path serves one range or the whole object, and the device's cache may keep it
      until expiry (`private, immutable`).
    - `POST …/fetched` counts a fetch, and the last one deletes. Redirects and confirmations
      are budgeted per IP range.
    - Without `[api.media]`, downloads answer 503. That configuration is development only.
  - **No caching proxy.** RustFS accounts for about 9 of the 22 ms of a loaded download. Each
    attachment is read by its recipients only, a few times, so a cache in front of RustFS would
    rarely hit.
    - Packs (M4) and GIFs are the only objects read by many. GIFs are cached in `api`'s memory
      (M4).
    - Packs get revisited with Prompt 13's numbers on the production hardware.
- Consequences:
  - The approved attachment row's "device-signed download" no longer holds. The new §1 row
    describes what replaces it, for approval.
  - Prompt 2's tests (`api_live`, `gate_m5`) moved to the redirect and the confirmation, and to
    legal sizes.
  - `api`'s avatar serving reuses the same frame adapter (`media::Frames`).
  - The test client now sets `TCP_NODELAY` like every other client in the tree.

## D-0081 — Prompt 6, milestone 2: grants held to the format and to per-account budgets; resumable uploads in parallel S3 parts (tus measured and removed)

- Date: 2026-11-17
- Status: accepted by the agent under the plan (D-0079); report `P06-M2.md`. The two
  threat-model §1 rows (resumable grants up to 24 h; budget records): **approved by the owner
  on 2026-11-17** (the gate).
- Decided by: agent (the protocol and the part size by measurement, as D-0079 §5 delegates)
- Context:
  - The prompt asks for upload grants bound to an exact padded size and a per-plan limit,
    resumable chunked uploads to RustFS (S3 multipart or tus, benchmark both), and per-account
    upload rate and storage quotas.
  - RustFS is reachable only from Songbird services (D-0035), so every byte passes through
    `api`.
- Options considered:
  - **Quotas.** A storage quota on the bytes held would need a link from objects to accounts,
    which the approved attachment row rules out. A **rolling volume budget** bounds storage
    just as well: at most budget × 30 days per account. Chosen, together with a grant-rate
    budget. Both are GCRA records, keyed, in `valkey-hot`.
  - **Resumable protocol.** Two options behind the same S3 multipart machinery:
    - fixed parts: `PUT …/parts/<n>`, `GET …/parts`, `POST …/complete`;
    - tus 1.0 core: `HEAD` and `PATCH`, the body split into consecutive parts, with
      `Upload-Offset` moving in whole parts.

    Neither buffers: each part streams straight into an `UploadPart` with its exact length.
  - **Part size:** 5, 16 or 64 MiB.
- Evidence:
  - `media_live::upload_protocols`: release build, Ryzen 9 7950X, Windows 11 Pro 10.0.26300.
    RustFS 1.0.5, SurrealDB v4.0.1 and Valkey 9.1.3 ran under podman 5 (WSL 2 VM: 4 vCPU,
    6 GiB), over loopback port forwarding.
  - One 256 MiB attachment per run; MB/s, median of 5:

    | Part size | Single `PUT` | Parts, 1 at a time | Parts, 4 at a time | tus, one `PATCH` | tus, one `PATCH` per part |
    | --- | --- | --- | --- | --- | --- |
    | 5 MiB | 255 | 79 | 288 | 83 | 58 |
    | 16 MiB | 376 | 157 | 508 | 144 | 156 |
    | 64 MiB | 297 | 228 | 731 | 223 | 192 |

  - tus is never faster than parts one at a time: it is the same sequence of `UploadPart`s.
    Parallel parts are 2 to 3.5 times faster, and only the parts protocol can run them.
  - The cost per part (RustFS commits each part) dominates small parts.
  - Live tests (`services/api/tests/media_live.rs`, `crates/s3/tests/rustfs_live.rs`,
    `crates/accounts/tests/registry_live.rs`):
    - interruptions mid-part and parts out of order;
    - racing first parts (one upload kept, the other aborted);
    - early completion refused (409);
    - another device, a wrong length or a part past the last refused;
    - reuse after completion refused;
    - the byte-exact result;
    - the budgets;
    - lengths outside the format refused.
- Decision:
  - Grants accept only lengths the attachment format produces, up to `max_bytes`, which now
    defaults to 2 GiB (D-0079).
  - Budgets per account: 300 grants per hour (burst 60) and 10 GiB per 24 hours, under
    `[api.media]`. Without that section (development only), there are no budgets.
  - **Resumable uploads use the parts protocol**, with **16 MiB parts** by default
    (configurable from 5 to 512 MiB, at most 10,000 parts). This is the best balance between
    throughput and how much a dropped mobile connection loses.
  - tus is removed: it never beats parts, adds a second protocol to audit, and needs a
    body-splitting stream with a lock.
  - A resumable grant renews for 1 h with each part and lasts at most 24 h
    (`GRANT_MAX_AGE`). Clients get no longer than that.
  - The registry records the multipart upload ID on the grant with compare-and-set.
  - The worker aborts every multipart upload whose grant is gone (`abort_abandoned_uploads`).
    This covers expiry, completion, device and account deletion, and crashes in one rule, so
    deletion paths need not track upload IDs.
- Consequences:
  - `crates/s3` gains create, upload part, list parts, complete, abort and list uploads, with a
    bounded parser and a fuzz target (`s3_multipart_xml`).
  - The grant decoder becomes `songbird_api::media::GrantRequest`, fuzzed as `upload_grant`.
  - Prompt 2's attachment test now uses a legal length: 4,096 bytes is not one.
  - Clients that want tus libraries map their chunks to parts.
  - To revisit with the apps: the part size on real mobile links, and whether more than four
    parallel parts helps.

## D-0080 — Prompt 6, milestone 1: the attachment format (STREAM, key-committing, Padmé), AES-256-GCM by default

- Date: 2026-11-17
- Status: accepted by the agent under the plan (D-0079); report `P06-M1.md`
- Decided by: agent (the AEAD by measurement, as D-0079 §5 delegates)
- Context: the prompt asks for files encrypted in fixed-size chunks with a streaming AEAD (stream,
  resume, verify chunk by chunk) and sizes padded into buckets. Prompt 4 left
  `AttachmentPointer.key` (64 bytes) and `digest` (32 bytes) opaque.
- Options considered:
  - Signal's format: AES-CBC with HMAC over the whole file. Nothing can be verified before the
    end, and it needs a separate incremental MAC to stream.
  - Per-chunk AEAD with random nonces: reordering and truncation go undetected without extra
    framing.
  - **STREAM** (as `age` and Tink's streaming AEAD): positional nonces and a last-chunk flag.
    Chosen.
  - Padding: power-of-two buckets (up to 100 % overhead) versus **Padmé** (at most 12 %,
    O(log log n) bits leaked). Padmé chosen, with a 1 KiB floor so thumbnails all look alike.
  - AEAD: AES-256-GCM versus ChaCha20-Poly1305, both from aws-lc-rs.
- Evidence:
  - `crates/content/tests/attachment_bench.rs`, release build, Ryzen 9 7950X, Windows 11 Pro
    10.0.26300, aws-lc-sys 0.47 with its prebuilt NASM objects; medians of 9 runs, encrypt and
    decrypt in MB/s. Both suites are equal at 64 KiB, where key derivation dominates:

    | Size | ChaCha20-Poly1305 | AES-256-GCM |
    | --- | --- | --- |
    | 1 MiB | 2,383 / 2,400 | 3,087 / 3,185 |
    | 64 MiB | 2,246 / 2,501 | 2,950 / 3,413 |

  - Every ARMv8-A phone core has the AES instructions, so the order should hold on phones. The
    ARM numbers come with the apps.
  - Tests in `crates/content/tests/attachment.rs` (10, including a proptest):
    - round trips at every chunk and padding boundary in both suites;
    - a flipped bit fails at its chunk; swapped chunks, truncation, a lying size and trailing
      bytes are refused;
    - a wrong key, salt, digest or version byte is refused before any chunk (no downgrade
      between suites);
    - non-zero padding is refused;
    - chunks open in any order.
  - `crates/proto` checks the size arithmetic exhaustively up to 4 MiB (every legal length
    inverts, every other length is refused) and with proptests to 1 TiB.
  - Vectors reproduced independently by `tools/attachment-vectors/check.mjs` (Node.js 26,
    OpenSSL 3.5).
  - Fuzz target `attachment_decrypt` (built; run with the gate's fuzz batch).
- Decision:
  - The format in PROTOCOL §7.1: HKDF-SHA256 from the 64-byte pointer key and a 32-byte header
    salt to a chunk key and a 32-byte key commitment (the pointer's `digest`); STREAM over
    64 KiB chunks; Padmé padding of zeros; version byte `1` (ChaCha20-Poly1305) or `2`
    (AES-256-GCM).
  - Apps write `2`, and readers accept both.
  - `digest` changes meaning from "SHA-256 of the object" (Prompt 4's comment) to the key
    commitment. No app has shipped, and the published content vectors keep their bytes.
  - The sizes live in `songbird_proto::media`, so `api` can refuse grants for lengths the
    format never produces without linking `songbird-content`.
- Consequences:
  - `songbird-content` now depends on `songbird-proto` and `zeroize` (both already in the tree).
  - `crates/client` cannot link `songbird-content` (`no_service_links_content` covers every
    crate), so the plan's "client streaming encrypt" lives in `songbird-content`. The client
    gets the transport side (resumable upload, ranged download) in M2 and M3.
  - On this machine, aws-lc-sys builds with `AWS_LC_SYS_PREBUILT_NASM=1`, because NASM is not
    installed. CI is unaffected.

## D-0079 — Prompt 6: the plan, and the owner's decisions it needs

- Date: 2026-11-17
- Status: accepted (owner, 2026-11-17, every recommendation)
- Decided by: owner, on the agent's plan `docs/reports/P06-plan.md`
- Context: Prompt 2 (D-0036) built single-use, exact-size grants, uploads streamed to RustFS and
  deletion after the last fetch or 30 days. Prompt 6 adds a chunked encryption format, resumable
  uploads, range downloads, packs and a GIF proxy. RustFS is reachable only from Songbird
  services (D-0035), so signed URLs are Songbird's own. Downloads are signed by a device today.
  Tenor's API closed on 2026-06-30.
- Options considered and evidence: in the plan ("Findings").
- Decisions (the agent's recommendations, all accepted by the owner):
  1. Downloads without device authentication: the object ID is the capability; a 10-minute
     signed URL serves range requests; fetches confirmed explicitly.
  2. 2 GiB per attachment; 10 GiB uploaded per account per 24 hours; 300 grants per hour.
  3. Packs with no account link, deleted by a management token or a year after the last fetch;
     200 assets and 300 MiB each.
  4. GIPHY behind a provider trait; `api` proxies search and images and never stores queries.
  5. Benchmarks decide AES-256-GCM versus ChaCha20-Poly1305, resumable parts versus tus, and a
     caching proxy.
  6. One branch and one PR for every milestone (the owner, 2026-11-17).
- Consequences: downloads stop naming devices (the attachment row in threat model §1 changes, for
  approval with M3); the attachment limit rises to 2 GiB; packs are anonymous; GIPHY's API key
  and terms are the owner's before deployment; M1 starts.

## D-0078 — Prompt 5 follow-ups: the security review's fixes

- Date: 2026-11-17
- Status: accepted; part of the follow-ups PR (report `P05-followups.md`, "Security review")
- Decided by: agent, on an independent read-only review of the follow-ups diff (a separate
  agent, given the code and documents, not the report's conclusions)
- Context: the review found two medium and four low findings, and four for information. It
  found no way for a server, member or outsider to forge a link proof or get a listed member
  removed past an honest server. Most findings were gaps in the apps' rule (the harness)
  against a malicious server.
- Decision:
  - **One external-commit rule** (`ds::check_external_commit`, medium). Apps checked only the
    link proof, so a malicious server could have them follow an external commit that also
    removed another member's leaf. The structural rule now lives in `crates/groups`, and
    the server and apps both run it:
    - only the joiner's own `ExternalInit` and `Remove`, inline;
    - the joiner's leaf is the authenticated device's;
    - the only leaf removed is the joiner's own old one;
    - no device twice.

    Apps also check that a commit's context names exactly the service key they pin
    (`extensions_allowed`), as the server does (low).
  - **Refused server proposals are kept aside** (medium). A member whose view of a device list
    is stale refused a valid server removal and dropped it. A later commit referencing it
    then could not be processed. Apps now keep it outside the OpenMLS pending store (their own
    commits never include it), and judge it again after refreshing the device lists, before
    processing a commit that references one they lack (`held`, `recheck_held`).
  - **A server removal of an empty leaf** is refused by apps (low).
  - **Commits no longer bring deleted IDs back into prune marks** (low–medium, GDPR). A commit
    names in a mark only devices whose rows still exist; deleted ones are found through the
    directory. Before, a commit after the final deletion could re-add the IDs and hold the
    deletion job's `remnants` check.
  - **A failing mark goes to the back of the queue** (`group_prune_later`, low), so one group
    that keeps failing cannot hold up the others.
  - **Link keys must be honest points** (D-0048's check, on decode; info). Implementations
    then cannot disagree about a proof under a small-order or non-canonical key. PROTOCOL
    asks apps for strict RFC 8032 verification.
  - **A commit that leaves the service's proposal out** (found while fixing): its devices are
    marked again from the queued proposals (`pending_server_removals`), whatever this node's
    snapshot says.
- Not changed, recorded (threat model §6):
  - **Channel accounting.** The class is spent before later failures (a mailbox outage, an
    idempotent replay). A refused post still costs its per-node token. This is stricter than
    configured, never looser.
  - **Prune passes.** No per-mark lease: every `api` node may handle the same mark. The work
    is idempotent, and candidates are looked up one by one.
  - **Groups made before D-0075** would need a context change naming the service. None exist
    in production.
  - **Key material.** The external-sender seed shares the cluster secret with the fan-out
    keys. HKDF outputs are not zeroized.
- Evidence (Windows 11, `rustc 1.99.1`; live: SurrealDB v4.0.1 and Valkey 9.1.3 under podman):
  - harness:
    - `a_join_may_remove_no_one_else_on_the_server_or_in_apps`: a link holder's and a
      member's second device's external commits removing Alice are refused by the server and
      by Bob's app;
    - `a_member_with_a_stale_view_catches_up_on_a_held_proposal`;
    - `apps_refuse_a_server_removal_of_an_empty_leaf_and_a_context_without_the_service`;
    - `a_commit_that_leaves_a_proposal_out_still_names_the_departed_device`;
  - `roles` unit test: small-order link keys refused;
  - live `devices_live::departing_devices_mark_the_groups_that_hold_them`: a commit naming a
    deleted device marks the group without its ID.
- Consequences: apps implement the external-commit rule, the pinned-key check and the held
  proposals as the harness does (PROTOCOL §6.8, §6.11).

## D-0077 — Prompt 5 follow-up 3: the channel rate class across the cluster, in `valkey-hot`, with the per-node budget in front and as the fallback

- Date: 2026-11-17
- Status: accepted; built and passing live (report `P05-followups.md`); the threat-model row
  and the fallback **approved by the owner on 2026-11-17** ("approve all")
- Decided by: agent, on the owner's approval of the follow-up at the Prompt 5 gate (2026-11-17)
- Context: D-0072's channel rate class (1 post a second per channel, burst 10) was per node. A
  channel's admins posting through several delivery nodes and `api` got each one's budget,
  and a post is stored for up to 2,048 devices.
- Options considered:
  - **A new store or service for the budget** was rejected: `valkey-hot` already holds every
    cluster-wide budget as a GCRA record on Valkey's clock (`messages::GCRA` for HTTP sends,
    the gate's request and broadcast budgets).
  - **A separate Valkey connection and key for the channel class** was rejected: the gate
    (`songbird_send::Gate`) is already on both transports' send path, with a `valkey-hot`
    connection and keys every node pins in the registry. The class is one more gate method
    (`Gate::channel`), and the record `q:c:<HMAC(group)>` comes from the same keys, so Valkey
    never sees a group ID.
  - **Replacing the per-node budget** was rejected. It stays in front of the cluster record,
    as a fast path: a node already over the class refuses without a round trip.
  - **When `valkey-hot` is down, failing closed** (refusing every channel post) was weighed
    against **falling back to the per-node budget**:
    - the gate fails closed for message requests, because they protect a person from
      strangers, and a block must not be skipped;
    - channel posts come from the channel's own admins (authorized posters, each also under
      its device's budget), and the class bounds storage amplification, not who may post;
    - failing closed would turn a `valkey-hot` outage into a channel outage.

    **Decided: fall back to the per-node budget**, which is D-0072's guarantee, counted
    (`channel_rate_local_only`) and covered by a runbook. Each post waits at most 250 ms
    (`CHANNEL_GATE_WAIT`) for Valkey, since a connection to an unreachable host can hang.
- Decision:
  - `RequestLimits` gains `channel_per_sec` (1) and `channel_burst` (10), used by both parts
    of the class (`[api.requests]`, `[delivery.requests]`).
  - The send path (`SendPath::channel_class`, both transports) runs:
    1. the per-node budget;
    2. then `Gate::channel` (`RegistryGate`: cost-weighted GCRA on Valkey's clock), within
       250 ms;
    3. refused: reason 1 `RateLimited` with the wait;
    4. unreachable or slow: the per-node decision stands, and the post is counted.
  - Without a gate (development), the per-node budget alone, as before.
- Evidence (Windows 11, `rustc 1.99.1`; live: SurrealDB v4.0.1 and Valkey 9.1.3 under podman):
  - `crates/send`:
    - `the_channel_class_is_shared_by_every_send_path`: two send paths with per-node budgets
      of 5 and one shared gate of 3 admit 3 in all;
    - `without_valkey_the_per_node_budget_decides_alone`: a store that is down, and one that
      never answers (each post bounded by the 250 ms wait), admit at the per-node rate and
      count it;
    - the existing `channels_have_their_own_rate_class` and `the_channel_budget_refills`.
  - Live `gate_p05::a_channels_rate_class_is_shared_by_the_websocket_and_http`: Alice posts 24
    times, alternating a delivery node's WebSocket path and `api`'s HTTP path, each with its
    own `valkey-hot` connection. 10 to 12 are admitted in all (each node alone would have
    admitted 10), nothing falls back, and the `q:c:` records hold no group ID.
- Consequences:
  - One threat-model §1 row (the keyed channel record in `valkey-hot`), approved by the owner
    on 2026-11-17. The §6 risk "the channel rate class is per node" holds only while `valkey-hot`
    is down.
  - Runbook: `docs/RUNBOOKS/delivery.md`, "`valkey-hot` unreachable".

## D-0076 — Prompt 5 follow-up 2: invite-link proofs members check, under a key the link's creator publishes in the roles extension

- Date: 2026-11-17
- Status: accepted; built and passing live (report `P05-followups.md`); the threat-model row
  **approved by the owner on 2026-11-17** ("approve all")
- Decided by: agent, on the owner's approval of the follow-up at the Prompt 5 gate (2026-11-17)
- Context: D-0071 left whether a joiner held a usable invite link to the server's word. A
  malicious server could admit any account to a group by external commit. Members would see
  the join, but could not tell it from an honest one.
- Options considered:
  - **A MAC key shared in the encrypted group info** (the owner's sketch) was weighed and not
    taken, for three reasons:
    - the encrypted info is served to anyone who opens any of the group's links (they need
      the name and picture), so every link holder would learn every link's MAC key and could
      prove for links they never held;
    - the server cannot check a MAC whose key it never sees, so it would accept joins its
      honest members then refuse (a fork);
    - the info is replaced by any role with `edit_info`, not only the links role.
  - **A signature instead (the "equivalent" the owner allowed).** The link's secret also yields
    an Ed25519 key pair. Its public key goes in the roles extension, which:
    - every member verifies in the MLS context;
    - the server can read, so it applies the same rule and an honest server never accepts a
      join members refuse;
    - only the `links` role changes.

    Knowing the public key forges nothing. The server keeps only `SHA-256(auth)` from the
    same secret, so it cannot sign.
  - **A separate context extension for the keys** was rejected: OpenMLS accepts a change to a
    custom extension only if `required_capabilities` names it, and every member's leaf would
    need a new capability. The keys are a section of the roles extension (version 2), which is
    already required. A group without link keys keeps version 1 byte for byte.
  - **The proof in a new bundle part** was rejected: members receive the commit message alone,
    not the bundle. It travels in the external commit's authenticated data, which the joiner
    signs as part of the commit and every member receives.
- Decision:
  - **Keys.** `proof` = HKDF-SHA-256(salt `songbird.v1/group-link`, the link's secret, info
    `proof`), an Ed25519 seed. The link's creator commits `handle → public key` into the roles
    extension before sharing the link: at most 16, ascending by handle. Publishing or
    withdrawing a key needs the `links` role (`roles::authorize`).
  - **The proof:**
    - the external commit's authenticated data, `1 | handle [16] | signature [64]`;
    - signed by the link's key over `"songbird.v1/link-proof\0" | group | epoch | handle |
      device | len u16 | leaf signature key`, so it cannot be moved to another group, epoch,
      device or leaf.
  - **One rule** (`links::verify`):
    - the server runs it on every join by link, requiring the proof to name the link the join
      is counted against (403 `proof`, nothing spent);
    - apps run it on every external commit from an account not yet in the group
      (`receive_join_checked` in the harness), and refuse to follow one without it;
    - rejoins of an account's own devices need no proof.
  - **The server keeps working as before:** handles, `SHA-256(auth)`, uses, expiry and
    revocation. Revoking a link is now also a commit withdrawing its key, so members refuse
    later joins by it even from a server that ignores the revocation.
- Evidence (Windows 11, `rustc 1.99.1`; live: SurrealDB v4.0.1 and Valkey 9.1.3 under podman):
  - `crates/groups`:
    - `links` unit test: a proof moved to another group, epoch, device or leaf fails, as do
      another handle, an unpublished link, another key, a truncated proof and another version;
    - `roles` unit test `link_keys_have_one_encoding_and_are_the_links_roles`.
  - `tests/groups/tests/link_proofs.rs`, 4 tests:
    - a join by link with its proof is accepted by the server and by members;
    - refused by the server (`LinkProof`) and by members: no proof, an unpublished link,
      the published handle signed with another secret, a valid proof made out to another
      device;
    - a rejoin needs no proof;
    - only the links role publishes or withdraws keys, and a withdrawn key stops joins by
      its link.
  - Live `gate_p05`:
    - in `invite_links_and_join_requests`, a join without a proof and one under an
      unpublished link get 403 `proof` and spend nothing, then the valid join succeeds and
      both members check Carol's proof themselves;
    - `parallel_joins_never_exceed_a_links_uses` joins with proofs.
- Consequences:
  - Apps derive three keys from a link's secret (`auth`, `info`, `proof`). They commit the
    proof key before sharing a link, and withdraw it when revoking.
  - One threat-model §1 row: link handles and proof public keys in the group context. The §6
    risk "whether a joiner held a link is the server's word" closes for apps that check.
  - A joiner whose link leaked is still admitted: the proof shows the link was held, not by
    whom (as before).

## D-0075 — Prompt 5 follow-up 1: the delivery service as every group's MLS external sender, proposing to remove devices that left the directory

- Date: 2026-11-17
- Status: accepted; built and passing live (report `P05-followups.md`); the threat-model rows
  **approved by the owner on 2026-11-17** ("approve all")
- Decided by: agent, on the owner's approval of the follow-up at the Prompt 5 gate (2026-11-17)
- Context: D-0073 left a gap. When an account is deleted or a device removed, its leaves (device
  ID, public keys, and for an account that held a role, its account ID in the roles extension)
  stay in every group's MLS state until a member happens to commit their removal. The server
  cannot edit a group's state without forking it.
- Options considered:
  - **The server rewriting group state** stays rejected (D-0073): it forks every member.
  - **Apps noticing on their own** (a member removes leaves whose device left the directory)
    was already allowed (D-0070's "dead devices"), but nothing makes it happen, and every
    member would race to do it.
  - **A server signing key inside the verify-only provider** was rejected: that provider's
    property is that it signs nothing (D-0066). The key lives in
    `crates/groups/src/external.rs`, used for one message type.
  - **OpenMLS's `ExternalProposal::new_remove`** needs a full client provider type (storage,
    randomness), which the server crates do not link. The proposal is encoded by hand (RFC 9420
    §6: 42 bytes, then the signature), then run through the service's own `PublicGroup` before it
    is queued, so an encoding mistake is refused, never stored.
  - **Trusting the server's word on who left** was rejected. The trust rule is the apps':
    commit a server removal only for a device no longer in its account's signed device list.
  - **Making commits include every queued server proposal** was rejected: a member who has
    not fetched the proposal yet would be refused. Instead the service proposes again after
    every commit that leaves a departed device in the group.
  - **Failing closed on a stale directory** (403) was rejected for the server's own check. The
    service proposes only removals the registry confirmed, and devices never come back, so a
    commit removing a device this node still lists means the node's snapshot is behind: the
    answer is 503 (retry).
- Decision:
  - **The key.** Ed25519, from the cluster secret (HKDF-SHA-256, salt `songbird.v1/groups`, info
    `external-sender`): every `api` node signs with the key every group names.
    `POST /v1/groups/ds` serves the public half; apps should also pin it.
  - **Every group names it.** Its context carries `external_senders` with exactly one entry: the
    key, with the basic credential `songbird.v1/ds`. Checked at creation and after every commit
    (`Limits::external_sender`): a member can neither drop the service nor add a second external
    sender.
  - **What the server may propose:** `Remove` only. External `Add`, context changes and every
    other kind are refused by the server and by apps. No other outsider proposes
    (`NewMemberProposal` refused).
  - **The trust rule** (`roles::Change::external`, `roles::Denied::Listed`): a commit that
    includes a server removal of a still-listed device is refused, whoever commits it, even an
    owner who could remove that person by role. Apps check a server proposal before storing it
    (`receive_server_proposal` in the harness), and check commits with the same rule.
  - **When.** Every registry transaction that disables devices (a primary's new device list,
    a linked device removing itself, both ways an account deletion starts) marks the groups
    holding them (`grp_prune:[group]`, with that group's departed devices). So does a commit
    that leaves a departed device in its group. `api`'s re-drive loop (every 5 s):
    - confirms each candidate in the registry, never on its cached snapshot alone;
    - queues one proposal per departed leaf (compare-and-set on epoch and revision, as
      leaving does);
    - fans them out to the listed members;
    - forgets the mark, unless a later mark came.

    Signing is deterministic, so a retried proposal is the same bytes under the same fan-out
    key.
  - **Apps** commit pending server removals soon after receiving them (with a random delay,
    so members do not race), or with their next commit. The removal needs no role.
  - **GDPR:** the marks hold group IDs and the departed devices' IDs for seconds. The final
    deletion strips the IDs from any mark left (`remnants` counts them).
- Evidence (Windows 11, `rustc 1.99.1`; live: SurrealDB v4.0.1 and Valkey 9.1.3 under podman):
  - `tests/groups/tests/server_removals.rs`, 4 tests:
    - a departed device is proposed once (again: no new proposal, the same bytes), members
      accept it, and the next commit removes it on the server and every client;
    - a server removal of a listed device is refused by a member checking it, and when
      committed anyway, by the server (`Forbidden(Listed)`) and by clients, even when the
      owner commits it;
    - an external `Add` signed with the service's key is refused by apps, by `/propose`
      and when committed;
    - groups must name exactly the service: none, another key, the key on a server without
      one, dropping it and adding a second are all refused.
  - `roles` unit test `server_removals_are_only_for_devices_that_left`; `external` unit tests
    (the RFC layout, the signature, determinism).
  - Live:
    - `devices_live::departing_devices_mark_the_groups_that_hold_them`: each disabling path
      marks exactly the right groups; a later mark survives; deletion strips the IDs;
    - `gate_p05::departed_devices_are_removed_through_server_proposals`, with the HTTP key
      endpoint: Carol's account deletion, the proposal confirmed in the registry while the
      node's snapshot is stale, members accepting it, Bob's commit answered 503 until the
      snapshot follows, then 200 with Carol's leaf gone, and nothing naming her after deletion.
- Consequences:
  - Threat-model §1 gains two rows (the service key in every group's context and its queued
    removals; the prune marks). Approved by the owner on 2026-11-17.
  - The GDPR gap of D-0073 closes once a member is online: a departed device's leaf goes with
    the next commit. A group none of whose members comes back keeps the leaves (threat model
    §6).
  - Rotating the key means a context change in every group; not built (§6).
  - Review finding 3's edge (D-0074): an owner whose devices are gone is now removed by the
    next commit, so succession happens then, not whenever someone happens to remove the leaf.

## D-0074 — Prompt 5: the security review's fixes

- Date: 2026-11-17
- Status: accepted; part of the Prompt 5 PR (report `P05-gate.md`, "Security review")
- Decided by: agent, on an independent read-only review of the whole Prompt 5 diff
- Context: the review found:
  - two high findings: a default-role change bypassed the role checks; an added KeyPackage
    was not bound to its device;
  - four medium: a group with no listed owner froze; reads had no budget; a fan-out could stall
    when the directory changed; outsiders' commits were processed before the membership check;
  - five low.
- Decision:
  - **Default role** (`roles::authorize`): a change to `policy.default_role` is a role change
    for every member it applies to, checked like any other. An admin can no longer make
    everyone an owner, or demote unnamed owners.
  - **Published KeyPackages only** (`ds::Applied::key_packages`,
    `Registry::key_packages_published`):
    - a commit may add a KeyPackage only if its device published it, as a single-use package
      claimed from the key directory (its reference kept in `mlskp_used` until it expires) or as
      its last-resort package (`device.mlslr_ref`);
    - otherwise 403 `key_package`, and nothing is stored;
    - without this, a member could add a leaf under another device's ID with keys of its own
      and speak as that device.
  - **Succession** (`roles::authorize`): when no owner is left in the group, whether every
    owner left or their devices are gone, the committer names new owners, from the highest
    role left. A vanished owner no longer freezes the group, and a read-only subscriber cannot
    take a channel while admins remain.
  - **`required_capabilities`** must be exactly Songbird's (roles extension, `SelfRemove`,
    basic credentials), at creation and after every commit.
  - **Outsiders first** (`api`): a commit or proposal from a device that may not read the group
    gets 404 before the state is decoded. A join by link is the one way in.
  - **Reads have a budget**: state, change log and community state, 5 a second per device,
    bursting to 20. Role checks read the roster only, never the state.
  - **Fan-outs finish** when a recipient left the directory between attempts: an idempotency
    conflict means a store under that key already completed.
  - **Docs:** join requests are the `add` role's (PROTOCOL §6.6).
- Not changed, recorded as risks (threat model §6):
  - role checks for metadata, links, requests and communities read the roster before the
    write, so one in-flight action by a just-demoted admin can land;
  - no per-account cap on creating groups, and groups are not deleted yet;
  - a client whose directory view differs from the server's may judge a commit differently;
  - one member can fill the 64-proposal queue until the next commit (which removes them).
- Evidence:
  - `roles` unit tests `the_default_role_moves_everyone_it_names`,
    `a_vanished_owner_has_successors_too`, and the heir in
    `leaving_is_the_leavers_and_owners_have_successors`;
  - `gate_p05` live, 10 of 10, with `a_member_cannot_add_a_leaf_it_made_up_for_another_device`
    and `outsiders_get_the_answer_for_no_group`. Every live add now goes through the key
    directory, as apps do;
  - groups, harness and send: 76 tests.
- Consequences:
  - Apps add people only with KeyPackages fetched from the key directory, which they did
    anyway.
  - One more registry table (`mlskp_used`), swept with expired packages, deleted with the
    device, counted in remnants.

## D-0073 — Prompt 5, milestone 5: groups in the GDPR export and deletion

- Date: 2026-11-16
- Status: accepted; built and passing live (report `P05-gate.md`); part of the Prompt 5 PR
- Decided by: agent, under D-0056 (GDPR, Prompt 3) and the standing instruction
- Context: every new store must be in the account export and go with the account (constitution;
  D-0056).
  - The stores are `grp`, `grp_fanout`, `grp_log`, `grp_link`, `grp_req`, `cmty` and
    `cmty_grp`.
  - Unlike the others, a group's MLS state is shared: the members' apps hold the same tree, and
    a server that edited it would fork the group (every later commit would fail for them).
- Options considered:
  - **The server rewriting the group's state** on deletion (dropping the leaves) was rejected:
    it forks the group for every member.
  - **The server as an MLS external sender** (RFC 9420 `external_senders`) proposing the
    removal, for the next committer to include, would remove the leaves within a commit. It was
    not built now:
    - it adds a server signing key to every group;
    - apps must decide which server proposals to trust (only for devices absent from the
      directory), which is a trust decision for the owner.

    It is offered as a follow-up.
  - **Scanning every group** for an account's devices on export was rejected (cost grows with
    the service): `grp` gains an indexed `devs` array, written with every commit.
- Decision:
  - **Export** (`Registry::export`):
    - `groups`: each group the account's devices are in, its epoch, the devices with their
      roles, and its community;
    - `group_requests`: pending requests to join, with their time;
    - the "not attributable" list explains what stays in groups after deletion.
  - **Deletion** (`delete_account_rows`, checked by `remnants`):
    - the account's join requests go (`grp_req.acct`, indexed);
    - group messages are no longer stored for devices the directory does not know (deleted
      accounts, removed devices). Commit fan-outs already skipped them.
    - **What stays** until a member commits the removal: the devices' leaves (device ID,
      public keys) and, for an account that held a role, its account ID in the roles extension.
      Apps commit the removal of devices that left the directory; anyone may drop a departed
      account's role entry (D-0070). Once the account's rows are gone, these no longer lead to
      the person on the server.
  - **Not attributable:** change-log entries (members' ciphertext, signed by a leaf key) and
    invite links (hashes; no creator recorded). Communities hold group IDs only.
  - **Fuzzing:** a `group_records` target for the decoders added since M1 (roles extension,
    registry roster, change-log entry, stored record), in the nightly run with `mls_wire` and
    `mls_commit`. The M3 and M4 request bodies are fixed-size splits with no indexing (clippy
    denies it), checked by their tests.
- Evidence:
  - `gate_p05` live: `groups_are_in_the_export_and_requests_go_with_the_account`. The export
    names the group, the device and its role (owner, member) and the pending request. After
    deletion, `remnants` is empty and the request list is empty.
  - Send: `devices_gone_from_the_directory_get_no_group_messages`.
  - Fuzz: `group_records` (numbers in `P05-gate.md`).
- Consequences:
  - A threat-model §6 note: what stays in group state after deletion, and why.
  - Follow-up for the owner: server-proposed removals (`external_senders`).

## D-0072 — Prompt 5, milestone 4: communities as opaque links run by the announcement group's admins; private channels capped at 2,048 devices with a rate class; receipt tiers

- Date: 2026-11-16
- Status: accepted; the benchmarks and caps **accepted by the owner on 2026-11-17** (report `P05-M4.md`);
  part of the Prompt 5 PR
- Decided by: agent, under D-0065 (owner: tiers §5, public channels §4, X-Wing §3) and the
  standing instruction (Proton-level bar)
- Context: Prompt 5 asks for:
  - communities (shared admins, an announcement group, opaque links, encrypted names);
  - private channels up to a benchmarked cap;
  - commit and Welcome costs at 1,024 and 5,000 members;
  - D-0065 §3 keeps X-Wing unless those numbers say otherwise.
- Options considered:
  - **Community admins as their own list on the server** was rejected: it would be a second
    source of truth that no client verifies. The announcement group's roles extension is
    already verified by every member (D-0070), so the server reads the community's admins from
    it.
  - **A community admin linking any group** was rejected: linking needs an admin of the group
    too, so nobody can pull a group into a community it did not choose. Unlinking needs either.
  - **Community state for anyone with the ID** was rejected: only the announcement group's
    members (as for group state, D-0067).
  - **The channel cap at 5,000** was rejected on the numbers:
    - a full-path X-Wing commit of a fresh 5,000-leaf tree is 5.6 MiB, over the 4 MiB bundle
      limit, and every subscriber would download it;
    - at 2,048 it is 2.3 MiB.
  - **Classical ciphersuites for large groups** were not adopted. Welcomes and add commits stay
    small with X-Wing (1.4 and 2.8 KiB). Its cost is full-path commits on fresh trees, 14 times
    classical, falling to about 24 KiB as the tree fills. The owner may still choose otherwise
    at the gate.
  - **A cluster-wide channel budget in `valkey-hot`** was not built yet: the per-node budget
    matches how WebSocket budgets already work (threat model §6).
  - **Server-enforced receipts** are impossible (receipts are encrypted). The rule is one
    function the apps share.
- Decision:
  - **Communities** (`PROTOCOL.md` §6.9):
    - `cmty:[id]` holds the announcement group and the encrypted info with its version;
      `cmty_grp:[group]` holds the community, so a group is in at most one;
    - at most 100 groups;
    - created by an admin of an announcement-only group (its `send` role at least `Admin`);
    - linking needs an admin of both; info by the announcement group's admins; deleting by
      its owners.
  - **Private channels** (§6.10):
    - `Limits::max_channel_members` is 2,048 devices; a group stays at 1,024. The limit
      follows the policy the commit leaves.
    - The send path's channel rate class is 1 post a second per channel, bursting to 10, per
      node (`send::groups::ChannelBudget`). Over it, reason 1 with the wait.
  - **Tiers** (`songbird_groups::tiers`):
    - up to 32 people: every device sends delivered receipts, with a 1 s window;
    - larger groups: primaries only, with a 10 s window;
    - channels: no receipts.
  - **rayon:** the delivery service never builds an update path, the only place OpenMLS uses
    rayon, so `api` runs no rayon threads; nothing is configured.
- Evidence (Windows 11, `rustc 1.99.1`; Ryzen 9 7950X; live: SurrealDB v4.0.1 and Valkey 9.1.3
  under podman):
  - `tests/groups/tests/scale.rs`, release: the tables in `P05-M4.md`. At 1,024 X-Wing leaves
    the server takes 8 to 13 ms per commit, and joining from a Welcome takes 45 ms.
  - Harness `a_channel_has_its_own_size_limit`.
  - Send: `channels_have_their_own_rate_class`, `the_channel_budget_refills`. Groups:
    `tiers::tests`.
  - `gate_p05` live, 7 of 7, with `communities_are_run_by_the_announcement_groups_admins`
    (every community cell refused for those who may not, accepted for those who may).
- Consequences:
  - One threat-model §1 row (communities) and one §6 risk (the community graph, channel
    subscribers seeing each other, large commits on fresh trees, the per-node rate class).
  - Apps should commit a key update soon after joining a large group or channel.
  - The caps are configuration (`Limits`); raising the channel cap needs a larger bundle
    limit and a fresh look at what each subscriber downloads.

## D-0071 — Prompt 5, milestone 3: invite links the server cannot read, joins by external commit, and join requests

- Date: 2026-11-16
- Status: accepted; built and passing live (report `P05-M3.md`); part of the Prompt 5 PR
- Decided by: agent, under D-0065 and the standing instruction (Proton-level bar)
- Context: Prompt 5 asks for invite links (with expiry, a use limit and revocation), "admin
  approval for new members", and joining without the server learning more than it must.
- Options considered:
  - **The server holding the link's secret** was rejected. The link carries a secret the app
    splits with HKDF: `auth` for the server, and a key for the group's encrypted info. The
    server stores `SHA-256(auth)`, so its database alone opens no link, and it never sees the
    key to the group's name and picture.
  - **Joining by a Welcome from an admin's device** (the admin's app is online and adds the
    joiner) was rejected for open links: the person would wait for an admin to be online. A
    join is an external commit (RFC 9420 §12.4.3.2) that the server accepts once the link is
    checked. It joins with the default role: external commits cannot change extensions.
  - **Counting a link's use before validating the commit** was rejected: a failed commit would
    spend the use. The use is counted in the transaction that stores the commit, so the last
    use goes to exactly one join, and a retried join that already won is answered again.
  - **Approval as an admin's signature over the request** was rejected as more machinery for
    the same effect: approving someone is adding them in an ordinary commit, which the roles
    rule already checks (`add` role), and the commit answers the request.
  - **Distinct answers for wrong, used-up, expired and revoked links** were rejected: one 404
    for all, and the secret compared in constant time.
- Decision:
  - **Endpoints** (`PROTOCOL.md` §6.8): `POST /v1/groups/links` and `/links/revoke` for the
    `links` role; `/links/open`; `/join`; `/requests`; `/requests/list` and `/requests/decline`
    for the `add` role.
  - **Opening** gives the group's state if the device may join now. If a join needs approval
    (the link's flag, or the group policy's), it gives only the encrypted info, no members.
  - **Limits:** 16 links per group; 256 pending requests per group, lapsing after 7 days;
    links live at most a year.
  - **Budgets:** opening, joining and asking have their own budget per account (1 a second,
    burst 5); managing links and requests uses the commit budget.
  - **Retention:** an hourly sweep forgets lapsed requests and expired links. Used-up links go
    when the group's next link is made.
  - **Registry:** `grp_link` (by handle, indexed by group and expiry) and `grp_req` (by group
    and account, indexed by group and time). `grp_log` gains an indexed `grp` field: reading a
    group's change log no longer scans every group's.
- Evidence (Windows 11, `rustc 1.99.1`; live: SurrealDB v4.0.1 and Valkey 9.1.3 under podman):
  - Harness: a stranger's external commit is refused by `apply_commit`, accepted by
    `apply_join` with the default role, and read by the members afterwards. A member's
    ordinary commit is refused by `apply_join`.
  - `gate_p05` live, 6 of 6. `parallel_joins_never_exceed_a_links_uses`: five people race a
    two-use link, one join per epoch, exactly two get in. `invite_links_and_join_requests`
    checks:
    - the `links` role (403 for a member);
    - a taken handle (409);
    - wrong and unknown links get one answer (404), also when they carry a join;
    - opening and joining by external commit (200, epoch 2), and the members reading the joiner;
    - a lost answer to a join recognised after the link is spent;
    - the use limit, expiry and the sweep, and revocation (403 for a member, then 404);
    - approval: info only on opening, 403 `approval` on joining, asking twice, 409 `member` and
      `open`, the list for members and 404 for outsiders, oldest first, approving by adding
      (the request is gone), declining;
    - opening links at speed: 429.
  - Registry, `api`, send, proto and groups suites: 205; e2e: 45.
- Consequences:
  - Two threat-model §1 rows (links; pending requests naming the account that asks) and one §6
    risk: whether a joiner held a link is the server's word. A malicious server can admit an
    account, but not hide it: every member sees the join, its account and its default role.
  - Apps must derive `auth` and the info key from the link's secret as §6.8 says.
  - A client-checkable link proof (members verifying that a joiner held a link they made) is
    possible later, if the owner wants it: the link's admins would share a MAC key in the
    encrypted info.

## D-0070 — Prompt 5, milestone 2: roles in an MLS extension every client verifies, mirrored on the server; leaving by proposal; encrypted metadata and change log

- Date: 2026-11-16
- Status: accepted; built and passing live (report `P05-M2.md`); part of the Prompt 5 PR
- Decided by: agent, under D-0065 (owner: the matrix, client-only cells) and the standing
  instruction (Proton-level bar)
- Context: Prompt 5 asks for:
  - roles owner, admin, moderator, member and read-only, in an MLS group-context extension that
    every client verifies, mirrored on the server;
  - a permission matrix with a negative test for every cell, on the client harness and on the
    server;
  - an encrypted, versioned metadata blob that only permitted roles may replace;
  - a signed, encrypted change log for newly linked devices.
- Options considered:
  - **Roles per device** were rejected: a person is an account, and their devices share a role.
  - **A role entry for every member** was rejected. Accounts not listed have the policy's
    default role (`Member` in a group, `ReadOnly` in a channel). That keeps adding someone
    a plain Add, and lets external commits (which RFC 9420 forbids from changing extensions)
    keep working.
  - **The server deciding roles from its own records** was rejected: the extension is in the
    MLS group context, so a server that lied about roles would be detected by every client. The
    server only mirrors it (in the roster) for the send path and `api`.
  - **Leaving by a commit of one's own removal** is impossible in MLS (OpenMLS refuses
    `CannotRemoveSelf`). A leaver sends a `SelfRemove` proposal; the server queues it and fans
    it out; the next committer includes it and needs no role to.
  - **The change log in clear for the server** was rejected: entries are ciphertext under a key
    the members share. The server checks only the committer's signature, so it cannot forge one.
- Decision:
  - **The extension** `0xF5B0` (MLS private use; `crates/groups/src/roles.rs`). It holds the
    policy, the least role for each of send, add, edit info, links and call, the default role
    and flags (channel, approval), plus the explicit roles. It has one encoding. A
    `required_capabilities` extension names it and `SelfRemove`, so every member must support
    both (OpenMLS enforces it).
  - **The matrix** is `roles::authorize`, run by the server before merging and by clients
    before accepting:
    - add a person: the `add` role;
    - add a device to an account already present: `Member`;
    - remove someone else: an admin who outranks them;
    - one's own devices and dead devices: anyone;
    - change the policy: `Admin`;
    - change a role: an admin outranking both the old and the new role, or an owner;
    - lowering one's own role: always;
    - at least one owner; when every owner leaves, the committer names a successor;
    - entries only for accounts still present.

    The cells no commit carries:
    - send: the send path, reason 14 `NotAllowed`;
    - edit info: `POST /v1/groups/meta`;
    - links and approval: M3;
    - calls: Prompt 7;
    - pin and delete others' messages: clients only (D-0065 §6).
  - **The roster** in the registry becomes format 2: `version 2 | policy [7] | n × (device,
    role)`. The send path reads it.
  - **Leaving:** `POST /v1/groups/propose` takes only a member's own `SelfRemove`. The group's
    state is compared and set on epoch and a new revision counter.
  - **Metadata:** `POST /v1/groups/meta`, up to 16 KiB, compared and set on its version, for
    roles at least `edit_info`. Returned with the state.
  - **Change log:** bundle version 2 carries one entry (`ciphertext ≤ 2 KiB | Ed25519
    signature` over a label, the group, the commit's epoch and the ciphertext). It is verified
    against the committer's leaf key and stored in `grp_log`, the newest 1,000 per group.
    `POST /v1/groups/log` serves it.
- Evidence (Windows 11, `rustc 1.99.1`; live: SurrealDB v4.0.1 and Valkey 9.1.3 under podman):
  - `crates/groups` `roles` unit tests (8): one encoding; every rule, with leaving and
    succession.
  - `tests/groups/tests/matrix.rs` (8): each commit-borne cell refused for the roles that may
    not, and accepted for one that may, **on the server and on a client**. Also leaving and
    succession, and that only self-removal is a standalone proposal.
  - Change-log tests: an entry signed by another member, or replayed from another epoch, is
    refused.
  - `crates/send`: `only_roles_that_may_send_send`, and rosters with one encoding.
  - `gate_p05` live, 4 of 4:
    - the M1 tests;
    - a member's removal of another refused (403);
    - "only admins can send" (reason 14), metadata by role (403, 200, 409), the change log for
      members, and leaving by proposal.
  - Everything else in the registry, `api`, send, proto and e2e live suites passes (188).
- Consequences:
  - Three threat-model §1 changes: the group row names roles; the metadata ciphertext; the
    change-log entries.
  - Apps must support the roles extension and `SelfRemove` (or OpenMLS refuses to add them).

## D-0069 — The test suite and clippy on Windows (development only)

- Date: 2026-11-16
- Status: accepted
- Decided by: agent
- Context: the owner develops on Windows 11, where `cargo nextest run --workspace --profile ci`
  failed 29 of 600 tests (the same 29 on `main` at `c5a14d1`) and clippy `-D warnings` failed on
  `unused_mut` in code whose only mutation is `#[cfg(unix)]`. CI and the servers run Linux, where
  nothing changes.
- Root causes and fixes:
  - **A refused loopback connection costs about 2 s on Windows** (it retries a refused SYN twice;
    Linux answers at once). The push mocks listened on `127.0.0.1` only behind a
    `https://localhost` URL; Windows resolves `localhost` to `::1` first, so every connection
    spent the whole 2-second connect timeout on `::1` (20 push-provider tests, and the M5 gate's
    "no push reached APNs"). The mock now listens on one port of both loopbacks (`127.0.0.1`
    alone where there is no IPv6 loopback). The dead-first-address fallback stays proved by
    `net::tests::a_dead_first_address_falls_through_to_the_next`. The link test
    `a_stopped_server_serves_nothing_more_even_on_open_connections` ends on that same refused
    reconnection: its bound is 1 s plus `REFUSAL` (2.5 s on Windows, zero elsewhere), still
    inside the 5-second timeout it proves is not waited for.
  - **Windows cannot open a directory as a `File`,** so the mailbox key store's directory fsync
    failed every write (7 `iggy::keys` tests). `sync_dir` is now Unix-only; elsewhere it does
    nothing (NTFS journals the rename; durability across a power cut is not promised on a
    development machine). Production (Linux) is unchanged.
  - **`/proc/no/such/dir` is an ordinary, writable path on Windows** (`C:\proc\...`), so
    `an_unwritable_log_stops_the_action` found its log writable. The test now places the log
    under a regular file, which no platform can create a directory in.
  - **`unused_mut`:** the five `DirBuilder`s that only Unix gives a mode carry
    `#[cfg_attr(not(unix), expect(unused_mut, reason = ...))]`.
- Evidence (Windows 11, SurrealDB, valkey-hot, valkey-jobs and RustFS under Podman, CI's
  environment variables without Iggy and age): clippy `--workspace --all-targets -D warnings`
  clean; the workspace without `songbird-api`, `songbird-jobs` and `songbird-push` 497/497, then
  those three one at a time with `-j 1` as CI runs them: 52/52, 12/12, 7/7. In one
  workspace-wide run, those three crates fight the e2e tests over the shared job streams (on any
  platform), and the jobs left in persistent valkey-jobs then fail the next run's deletion tests.
- **`cargo xtask dev-env`** read `/dev/urandom`, which Windows lacks: its secrets now come from
  `getrandom::fill` (the `getrandom(2)` system call on Linux, `ProcessPrng` on Windows).
  `getrandom` 0.4.3 was already a workspace dependency, so xtask adds an edge, not a crate. On
  Windows `.env` takes its directory's ACL (the user's profile) instead of mode 0600.
- **`cargo xtask compose`** ran `docker compose`, and Podman Desktop on Windows installs no
  `docker` command: with none, it now runs `podman compose` (which drives Docker Compose through
  the Podman machine's API) and applies the Podman override. On a failure there, it says how to
  restore the machine's API (`podman machine stop`, then `start`). On the owner's machine that
  restart alone did not help: `win-sshproxy` refused to start because a stale
  `%TEMP%\podman\podman-machine-default-api.sock` from an earlier run could not be bound again.
  Deleting it, then restarting the machine, restored the API.
- Verified on Windows: `cargo xtask dev-env --force`, then `cargo xtask compose up` (all seven
  services healthy, Iggy and LiveKit included), `ps` and `down`. With the whole stack and CI's
  variables, Iggy's included (`SONGBIRD_REQUIRE_IGGY=1`), the same partitioned run passed again:
  497/497, 52/52, 12/12 and 7/7.
- Consequences: no test is skipped or weakened on Linux, and Linux with `docker` takes the same
  path as before.
## D-0068 — Prompt 5, milestone 1: the supply chain of OpenMLS and the client harness

- Date: 2026-11-16
- Status: accepted; cargo-deny, cargo-audit and cargo-vet pass (CI's versions); the licence
  exceptions **approved by the owner on 2026-11-16** with the M1 gate ("Approve all three")
- Decided by: agent, under D-0065 (owner)
- Context: D-0065 §1 brought OpenMLS into the workspace, and D-0066 the test harness on OpenMLS's
  RustCrypto provider. cargo-deny refused three crates' licence and one advisory; cargo-vet
  wanted 116 crates vetted.
- Evidence and decision:
  - **Licences:** `hpke-rs`, `hpke-rs-crypto` and `hpke-rs-rust-crypto` are MPL-2.0. They come
    only through `openmls_rust_crypto` in `tests/groups`, which no service links (the
    `crates/groups` manifest guard). MPL-2.0 is file-level copyleft; it binds code that is
    distributed, which test crates are not. Per-crate exceptions, these three only.
  - **Advisory RUSTSEC-2026-0387** (`crypto-bigint` 0.5.5: secret-dependent branches in
    constant-time arithmetic). Ignored with a review date of 2027-02-16:
    - it reaches the tree only through the harness's RustCrypto provider (its P-256/P-384 code);
    - Songbird groups use X-Wing and Ed25519, never those curves, and a test run has no
      observer for a timing side channel;
    - the fix (0.7.6) needs `elliptic-curve` 0.14, which OpenMLS's providers have not adopted.
  - **cargo-vet: 116 exemptions,** each with a note. cargo-vet resolves every optional feature,
    so OpenMLS's optional backends (libcrux, RustCrypto, SQLite storage) count as dependencies
    of `crates/groups` even though `default-features = false` never builds them. A
    `safe-to-run` policy for the harness changed nothing for that reason, and was not kept.
    - **11 are in the server build** (`api` only; delivery, worker and push do not link OpenMLS,
      shown by `cargo tree -i openmls`): `openmls`, `openmls_traits`,
      `openmls_serialization_helpers`, `tls_codec`, `tls_codec_derive`, `rayon`, `rayon-core`,
      `crossbeam-deque`, `crossbeam-epoch`, `postcard`, `cobs`. Noted "audit backlog".
    - **105 are never built for a server.** Noted as such.
    - Totals now: 167 fully audited, 26 partially, 374 exempted.
  - **cargo-audit** (0.22.2) reads every lockfile entry, so it also reports OpenMLS's optional
    backends, which cargo-deny's feature graph leaves out. Six findings, none on `main`
    (479 crates, clean), all ignored in a new `.cargo/audit.toml` with their reasons:
    - RUSTSEC-2026-0387 (`crypto-bigint`, above): built in the test harness only;
    - RUSTSEC-2026-0329, -0330 and -0331 (`libcrux-hmac-drbg`, `libcrux-kem`: panics on some
      lengths and short keys), RUSTSEC-2026-0459 (`libsqlite3-sys`: an SQLite CVE) and
      RUSTSEC-2026-0173 (`proc-macro-error2` unmaintained): never built at all (`cargo tree
      -i` finds no path, tests included).
- Consequences: the audit backlog grows by 11 crates that `api` runs, and by 105 that ship
  nowhere. On Windows, `cargo vet` calls the store "not correctly formatted" until `cargo vet fmt`
  rewrites its line endings; the content does not change (a cargo-vet quirk; CI runs on Linux).

## D-0067 — Prompt 5, milestone 1 (integration): groups in the registry, commits over `api`, group messages fanned out from the roster

- Date: 2026-11-16
- Status: accepted; built and passing live; the M1 gate (`P05-M1.md`) and the two
  threat-model §1 rows **approved by the owner on 2026-11-16**
- Decided by: agent, under D-0065 (owner) and the standing instruction (Proton-level bar)
- Context: D-0066's core needed a home for each group's state, an authority for its epoch, a
  way for commits and Welcomes to reach devices, and a send path for group messages.
- Options considered:
  - **Keep the epoch in the mailbox** (D-0026, flag `0x01`). Rejected: a commit must be
    validated against the group's state before anyone stores it, and that state lives with the
    registry, not in each mailbox partition. The flag is retired before the gate.
  - **Fan out from a worker job.** Rejected: the worker has no send path, `api` does (D-0044).
    `api` fans out itself and re-drives what a crash interrupted.
  - **Let clients list a group message's recipients,** as a shared body does today. Rejected:
    the server knows the roster. Fanning out from it means a removed device never receives a
    byte, and membership replaces D-0064's interim contact-key rule.
  - **Fan-out keys from the group and epoch alone.** Rejected: a member could send something
    under the same key to the same devices first, and the real commit would be dropped as a
    replay. The keys are an HMAC under a key derived from the cluster secret.
  - **Delivery reads `PrivateMessage`s through `crates/groups`.** Rejected: delivery would link
    OpenMLS. The allocation-free prefix parser moved to `songbird-proto` (`mls.rs`).
- Decision:
  - **Registry** (`crates/accounts/src/groups.rs`): `grp:[group]` holds the epoch, the
    D-0066 record, the roster (16 bytes per device, sorted) and the hash of the last commit.
    `commit_group` compares and sets the epoch and writes `grp_fanout:[group, epoch]` in one
    transaction (the `put_device_list` pattern).
  - **`api`** (`services/api/src/groups.rs`, PROTOCOL §6.2–6.4): `POST /v1/groups`,
    `/v1/groups/commit` and `/v1/groups/state`.
    - A per-device commit budget (2 a second, burst 10, keyed records).
    - CPU work in `spawn_blocking`.
    - The answer only after every recipient's mailbox stored the fan-out.
    - A retried winning commit answered 200 again.
    - `redrive` every 5 s for fan-outs older than 10 s.
  - **Send path** (`crates/send/src/groups.rs`, PROTOCOL §6.5): the `GROUP` flag `0x40` and
    the `Rosters` trait, with a per-node cache (papaya, at most 1 s, refreshed at once for a
    newer epoch). The message's epoch may be the roster's or the one before. New reasons:
    12 not a member, 13 invalid group message.
  - Pending devices count as unknown to groups (`Directory::listed_account`).
- Evidence (Windows 11, `rustc 1.99.1`):
  - `crates/send`: `group_messages_go_to_the_roster_and_only_from_members` (roster only, not
    the sender, previous epoch accepted, seven refusals with nothing stored) and
    `group_messages_without_rosters_are_unavailable`.
  - `crates/proto`: `group_messages_name_the_group_and_list_no_devices` (round trip, every flag
    rule) and the prefix parser's tests.
  - 219 tests across the changed crates pass; clippy `-D warnings` is clean on them.
  - `tests/e2e/tests/gate_p05.rs`, live (SurrealDB v4.0.1 and Valkey 9.1.3, the pinned images,
    under podman; memory mailbox), **3 of 3, ten runs in a row (30 of 30)**:
    - create, add, Welcome, state, a group message, removal, and a removed device refused
      after the roster cache's second;
    - five members committing concurrently over HTTP, one winner per epoch, no fork;
    - a retried commit answered once; an interrupted fan-out re-driven exactly once.
  - The existing live suites with the new schema and send path: `crates/accounts`,
    `services/api`, `crates/send`, and in `tests/e2e`: `invariants`, `send_api`,
    `registration`, `restore`, `allocations`, `receipts_load`. All pass.
  - `gate_m5`, `gate_p03` and `gate_p04` need RustFS and `valkey-jobs` and **did not run here**.
- Consequences:
  - Threat model §1 gains two rows (below in the M1 report), for the owner.
  - The second-long window for removed devices is an open risk (§6).
  - Groups are not yet in the GDPR export and deletion; they get there with M2's roles, since
    an account's deletion must also remove its leaves.

## D-0066 — Prompt 5, milestone 1 (core): OpenMLS `PublicGroup` behind a verify-only aws-lc-rs provider; X-Wing `0x004F`; group state as postcard; commits over HTTP

- Date: 2026-11-16
- Status: accepted; built (`crates/groups`, `tests/groups`); integrated by D-0067; the M1 gate
  **approved by the owner on 2026-11-16**
- Decided by: agent, under D-0065 (owner) and the standing instruction (Proton-level bar)
- Context: D-0065 §1 and §3 needed a concrete provider, ciphersuite, state format and transport.
- Options considered and evidence (Windows 11, `rustc 1.99.1`, release build):
  - **The server's provider: verify only.** Hashing, Ed25519 verification (with D-0048's
    honest-key check), HMAC and HKDF on aws-lc-rs; AEAD, HPKE, signing and key generation return
    errors. The delivery service never holds a group secret, so it cannot be made to use one.
    - Known answers: RFC 5869 case 1, RFC 8032 test 1.
    - OpenMLS's RustCrypto provider plays the clients and interoperates byte for byte (every
      harness test).
  - **The ciphersuite: X-Wing `0x004F`**
    (`MLS_128_MLKEM768X25519_AES128GCM_SHA256_Ed25519`, draft-ietf-mls-pq-ciphersuites,
    provisional code point).
    - Chosen over `0x004D` (an older X-Wing draft suite that only libcrux implements); RustCrypto
      implements `0x004F`.
    - Groups accept only `GROUP_CIPHERSUITES` (one constant). The KeyPackage upload check (D-0051)
      still allows `0x0001`/`0x0003` until M1's integration extends it.
    - A provisional code point that changes later means new groups under the new value, since
      every client is ours.
  - **Stored state: OpenMLS's public storage format, as postcard, tagged with its storage
    version.** This replaces the plan's "RFC 9420 wire bytes", because OpenMLS rebuilds a
    `PublicGroup` from them only through `from_external`. That call checks the lifetimes of
    never-updated leaves, so a member idle beyond 100 days (D-0051) would make the group
    unloadable.
    - postcard 1.1.3 (`cobs`, `serde`; a specified, stable format) instead of JSON: the stored
      tree is 1.67 KB per member against 6.26 KB (21 X-Wing members: 35,121 bytes against
      131,461).
    - Records failing to decode are refused (fuzz target `mls_commit`).
  - **Commits travel over HTTP to `api`, not in the WebSocket `Send` frame.** X-Wing commits grow
    about 1.2 KB per unmerged leaf (adding 20 members one at a time: 5,479 to 32,611 bytes), past
    the 64 KiB envelope and 1 MiB frame limits long before 1,024 members.
    - Group application messages stay on the WebSocket. There the send path reads only the
      `PrivateMessage` prefix (group, epoch, content type), allocation-free, and checks the
      roster.
    - M4 measures commits and Welcomes at 1,024 and 5,000 members; D-0065 §3 comes back to the
      owner if they are too large.
- Decision (Songbird's checks, on top of OpenMLS's RFC 9420 validation, before anything is
  merged):
  - a member commit is signed by the leaf whose credential is the authenticated device;
  - credentials are basic, naming a 16-byte device the directory knows, and are never changed by
    an update;
  - only add, remove, update, self-remove, and external init (external commits only) proposals;
  - an external commit only for an account already in the group, removing at most the joining
    device's own old leaf (RFC 9420 §12.4.3.2). A reinstalled device is a new device: it joins,
    then a member commit removes the dead leaf;
  - at most 1,024 leaves and a 4 MiB bundle;
  - the Welcome has exactly one secret per added KeyPackage;
  - the uploaded `GroupInfo` is the new epoch's, signed by the committer;
  - the group is consumed by `apply_commit` and returned only on success, so half-checked state
    cannot be used.
- Evidence:
  - `tests/groups`:
    - `lifecycle`, 11 tests: every refusal above, adds and removes and updates, reloads from
      stored bytes, an application message readable by the others;
    - `convergence`: six concurrent commits, one winner per epoch, no fork; and a property test,
      24 random sequences of adds, removals and races, in which every honest client always has
      the server's epoch and roster and can read every other member.
  - `crates/groups`: 9 unit tests, among them the wire parsers' malformation and minimality
    tests and the manifest guard (no service links OpenMLS's client providers or the harness).
  - Fuzz targets `mls_wire` and `mls_commit`, written and type-checked. **Not yet run:** this
    machine has no nightly toolchain; they run before the M1 gate.
- Consequences:
  - New crates in the server build: `openmls`, `openmls_traits`,
    `openmls_serialization_helpers`, `tls_codec`, `tls_codec_derive`, `rayon`, `rayon-core`,
    `crossbeam-deque`, `crossbeam-epoch`, `postcard` and `cobs`. Each needs a cargo-vet entry.
  - `Cargo.lock` grows from 479 to 600 entries. Most are OpenMLS's optional backends, which
    Cargo resolves but never builds, plus the harness's test-only RustCrypto.
  - OpenMLS upgrades must keep stored records loadable (a fixture test with the integration).

## D-0065 — Prompt 5: the plan, and the owner's decisions it needed

- Date: 2026-11-16
- Status: accepted (owner, 2026-11-16: "Approve all"); §1 (the server validates with
  `PublicGroup`) and §2 (the roster) to be reversed by D-0333 M3, whose plan the owner approved
  on 2026-12-16; they stand until M3d is built
- Decided by: owner (every recommendation below), on the agent's plan `docs/reports/P05-plan.md`
- Context:
  - Prompt 5 asks for "OpenMLS for validation", but D-0051 kept OpenMLS off the server
    (194 crates with its crypto providers).
  - Server-side authorization needs a roster, which is group metadata.
  - Issue #24 asks for post-quantum groups.
  - Public channels and delivered receipts in large groups are open owner decisions.
- Options considered and evidence: in the plan ("Findings"). In short:
  - OpenMLS's core needs no crypto backend; aws-lc-rs 1.19.0 has ML-KEM-768 and SHA3-256 for
    X-Wing.
  - Two permission cells (pin, delete others' messages) live inside ciphertext the server never
    sees.
- Decisions (the agent's recommendations, all accepted by the owner):
  1. OpenMLS `PublicGroup` on the server with Songbird's own aws-lc-rs provider; D-0051's parser
     stays the upload check.
  2. The server keeps the roster (devices, accounts, roles, epoch) and nothing else in the
     clear; a new threat-model row.
  3. X-Wing by default for every new group, unless the 1,024-member benchmark says otherwise.
  4. No public channels in Prompt 5.
  5. Delivered receipts from every device up to 32 members, primaries only from 33 to 1,024,
     none in channels.
  6. Pinning and deleting others' messages are enforced by clients only.
  7. One branch, one PR, a commit per milestone (M1 to M5).
- Consequences: OpenMLS (core only) joins the workspace behind a Songbird provider on aws-lc-rs;
  new groups are post-quantum; a roster row goes to threat model §1 for approval with M1; public
  channels stay an open owner decision for a later prompt.

## D-0064 — Prompt 4: the independent security review's findings, fixed

- Date: 2026-11-16
- Status: accepted; built (report `P04-gate.md`, "Security review"); amends D-0059, D-0061,
  D-0062 and D-0063; **approved by the owner on 2026-11-16** with the Prompt 4 gate
- Decided by: agent, at the owner's bar
- Context: the review of `120c7a5..HEAD`, by an independent read-only reviewer, found one high,
  two medium, one low–medium and two low issues, all confirmed against the code.
- Decision (the fixes):
  1. **High: a shared body skipped the contact gate and blocks.** A send with the shared-body
     flag reached any closed account with no key, no request budget and no block check.
     - Fix: a shared body is classified like a broadcast. Every closed account it reaches needs
       its key in the combined `ACCESS` key, which the frame now allows with a shared body; a
       request is never a shared body.
     - There is no allocation when every account is open (the development directories and the
       allocation gate). Prompt 5 replaces this with group membership.
  2. **Medium: a block could be detected through idempotency.** A dropped request wrote no
     idempotency record, so reusing its key (for other devices, or a subset) answered
     differently.
     - Fix: a dropped send now stores the whole send, under its own key, already expired: never
       fetched or routed, swept. The record and every answer match a delivered send's.
     - The sender's own envelopes go on live under a derived key. The expired copy waits for the
       next sweep (minutes); the risk is listed in threat model §6.
  3. **Medium: a linked device could open the account,** bypassing the primary-only loosening
     rule, and blocks never applied to open accounts.
     - Fix: opening the account (false to true) is refused unless the primary asks, checked in
       the profile's transaction (`put_profile_as`).
     - Sends to an open account go through a new `Open` lane, where the gate drops those from
       senders it blocked. That is one registry lookup, for open accounts only.
  4. **Low–medium: the profile key was inside the committed content,** so a report would hand
     moderators the sender's profile key, and with it its access key.
     - Fix: it moves to `Plaintext.profile_key`, beside the franking key, outside what a report
       reveals. `Content` field 5 is reserved.
     - There are now 33 vectors (new: `plaintext_accept`), and the independent compiler agrees.
     - `songbird-admin reports open` prints the rendered message, not raw bytes.
  5. **Low: a sender missing from the snapshot was stamped as sealed.** It is now refused as
     unavailable (retry); only the sealed endpoint's sentinel is sealed.
  6. **Low: configuration gaps.**
     - `max_broadcast_accounts` must not exceed `broadcast_burst`.
     - Every node pins a keyed fingerprint of the requests secret in the registry, and a node
       with another secret refuses to start. A worker with the wrong secret could otherwise "verify"
       a deletion that missed the block rows.
     - A franking key that differs between delivery and `api` stays a deployment check (runbook).
  7. **Notes:**
     - keyed tags are now length-framed;
     - the directory loader's comment is corrected;
     - group-report dedupe (the first reporter takes a shared body's slot), re-reporting after
       deletion and replays past a deadline are recorded in the gate report.
- Evidence:
  - new unit tests:
    - shared bodies need every closed member's key;
    - an unknown sender is refused;
    - open accounts take anyone, but their blocks apply;
    - a dropped request's key, reused for other devices or a subset, gets reason 7 as an
      undropped one does, and a retry is answered as a retry with the sync transcript once;
    - the profile key never appears in the committed bytes;
  - `blocks_live`: only the primary opens an account; a node with another secret is detected;
  - `gate_p04`: a shared body refused without the keys and delivered with them;
  - `tools/content-vectors` 33 of 33; all suites re-run (`P04-gate.md`).
- Consequences: groups need their members' profile keys (shared inside the group) until
  Prompt 5. A dropped send briefly occupies the recipient's mailbox, unreadable, until the next
  sweep.

## D-0063 — Prompt 4, milestone 5: reporting with message franking; reports sealed to an offline moderation key

- Date: 2026-11-16
- Status: accepted; built (report `P04-M5.md`, and the Prompt 4 gate `P04-gate.md`); the gate
  and the two threat-model §1 rows **approved by the owner on 2026-11-16**
- Decided by: agent, under the owner's plan (D-0058) and standing instruction (Proton-level bar)
- Context: Prompt 4: "The reporter submits the plaintext and the franking opening; the server
  verifies the commitment it stamped at send time, then queues a minimal report for moderation
  with short retention. Nothing else about the conversation is revealed."
- Options considered:
  - **Storing reports in the clear** for moderators was rejected: the registry and its backups
    would hold message plaintext. Reports are sealed to a moderation key whose private half stays
    offline, so the servers can verify and queue but never read them back.
  - **Naming the reporter in the report** was rejected as more than moderation needs; repeat
    reports are stopped by the keyed stamp ID and the budget.
  - **Several messages (context) per report** was rejected: the prompt says nothing else about
    the conversation, and each message carries its own stamp, so an app may send several reports.
  - **Decoding the content on the server** to check it is a message was rejected (the server
    never links `songbird-content`); moderators decode it in `songbird-admin`.
- Decision:
  - `POST /v1/reports` with the binary body of PROTOCOL §5.14 (`songbird_proto::report`, fuzzed).
  - **Checks, in order:** the reporter's budget (spent first), the franking key, the 30-day
    window, the stamp (sender attested or sealed; this recipient or a group), then the commitment
    (constant time).
  - **The minimal report:** eight fields, sealed with `seal_with(Domain::Report, …)` (salt
    `songbird.v1/report`). The row is named by a keyed hash of the stamp's tag (one per
    message), kept 30 days (at most 90), and swept by the worker.
  - **`songbird-admin reports`:** `keygen`, `list`, `open` (decrypt and decode) and `delete`
    (audit-logged).
  - `[api.reports]` is required in staging and production, and needs `[api.requests]` and
    `[api.send] franking_key`.
- Evidence (Apple M5 Pro, macOS 27.2.1):
  - verification known answers (identified, sealed, group, other reporter, other sender, other
    words or key or commitment or time, forged tag, unknown or previous key, too old, future);
  - the commitment's known answer equals `songbird_content`'s, and the live test checks both
    implementations agree on random keys;
  - `gate_p04` live:
    - a request reported by its recipient, queued sealed;
    - duplicate 409; another reporter, other words or another sender 403; garbage 400;
    - only the moderation key opens it, the content is not in the clear, and no reporter is in
      it;
    - floods give 204, 409 ×4, 429 ×2;
    - export and deletion of Prompt 4's stores;
  - admin seal and open tests; fuzz `franking` (with reports), 60 s: 27,774,418 runs.
- Consequences: a moderation key for the owner to generate and hold offline; two threat-model §1
  rows. Reports of sealed sends name a claimed sender only.

## D-0062 — Prompt 4, milestone 4: the contact gate, message requests, blocking, rate limits per conversation type, broadcast lists

- Date: 2026-11-16
- Status: accepted; built (report `P04-M4.md`); the gate and the three threat-model §1
  rows **approved by the owner on 2026-11-16**
- Decided by:
  - owner: access key or request (D-0058 §3); tighten from any listed device, loosen from the
    primary (D-0058 §4);
  - agent: the design below.
- Context: Prompt 4's server part: message requests the recipient controls, rate-limited; a
  server-side drop of blocked identified senders with block lists stored as little as possible;
  rate limits per conversation type; broadcast lists rate-limited as bulk.
- Options considered:
  - **A contact list on the server** was rejected: it is a social graph. The sender proves
    contact by holding the recipient's access key, which only contacts hold (D-0054).
  - **Checking access keys with a store query per send** was rejected (hot path). The directory
    snapshot every node already holds (D-0036) gains each account's key, open flag and request
    policy; profile and policy changes bump its version.
  - **Blocks as account IDs** were rejected. They are keyed hashes of the pair, with a keyed
    owner tag and a per-owner counter, and the full list syncs between the user's devices in
    encrypted content.
  - **Telling a blocked sender** was rejected (WhatsApp does not either). To keep the block
    invisible:
    - its requests are accepted and dropped;
    - the budgets are spent before the block check;
    - the timing difference is stated as an open risk.
  - **Requests over HTTP only** were rejected: one gate behind a trait (`songbird_send::Gate`),
    used by the WebSocket and `PUT /v1/messages` alike.
- Decision:
  - **Lanes** (PROTOCOL §5.10): sync, direct, broadcast, request, group, sealed, decided from the
    snapshot. No allocation for 1:1 sends; access keys compared in constant time. Reason 10
    ("access required") and 11 ("invalid request").
  - **The gate** (`RegistryGate`):
    - budgets per sender, per pair and per recipient for requests, and accounts per hour for
      broadcasts. These use a cost-weighted GCRA in `valkey-hot` under keyed names and fail
      closed;
    - then the request policy and the block row in SurrealDB.
    The keys derive from `[api.requests]` and `[delivery.requests] secret` (and the worker's
    `requests_secret`).
  - **Endpoints:** `PUT`/`DELETE /v1/blocks`, `GET`/`PUT /v1/account/requests`, with D-0058's
    tighten/loosen rule.
  - **Per-class rate limits:** group sends get their own budget within the per-device one (10 a
    second, burst 40, on both transports). Requests and broadcasts are budgeted per account
    across the cluster. Channels wait for Prompt 5.
  - **GDPR:**
    - the worker deletes an account's block rows by owner tag and verifies none are left;
    - the export reports the policy and the block count;
    - the policy flag goes with the account row.
  - **Static development directories** treat every account as open, so the delivery invariants,
    load and allocation tests are unchanged; a registry directory is closed by default.
  - `SEALED_SENDER` moves into `songbird-send`; the sealed endpoint refuses `ACCESS`/`REQUEST`.
- Evidence (Apple M5 Pro, macOS 27.2.1; compose stack under podman without Iggy):
  - `crates/send`, 22 tests, among them every lane's rules, silent drops, floods (one to many,
    many to one, one pair), a blocked sender seeing the same budgets, broadcasts (keys, size,
    budget), groups and sealed sends unaffected, and no gate meaning unavailable;
  - `blocks_live` (2): keyed rows; 1,020 racing adds never exceed 1,000; deletion by owner; the
    policy and profiles bump the directory;
  - `gate_p04` (2, live): every rule end to end over the WebSocket and HTTP, with
    stamps verified, the linked device refused to loosen, and floods held cluster-wide;
  - the earlier live tests updated to the contact flow (`registration`, `gate_m5`, `send_api`)
    pass, and the non-live suite passes (555).
- Consequences:
  - Apps must publish a profile at registration and handle reasons 10 and 11.
  - Blocking rotates the profile key (a client rule).
  - Three threat-model §1 rows.
  - `[api.requests]`, `[delivery.requests]` and the worker's `requests_secret` are required in
    staging and production.
  - The open risks (timing, sybil recipient budget, snapshot reloads, ephemeral frames) are in
    threat model §6; shared bodies, idempotency and open accounts were fixed by D-0064.

## D-0061 — Prompt 4, milestone 3: franking stamps and disappearing envelopes; the `Send` frame's hints

- Date: 2026-11-16
- Status: accepted; built (report `P04-M3.md`); the gate and the two threat-model §1 rows
  **approved by the owner on 2026-11-16**
- Decided by: agent, under the owner's plan (D-0058) and standing instruction (Proton-level bar)
- Context: Prompt 4 asks for reporting with message franking (the server verifies the commitment
  it stamped at send time) and for an envelope flag that expires undelivered envelopes early.
  Both need something the server can see; the content stays opaque.
- Options considered:
  - **Hints inside the ciphertext** were rejected: the server would have to parse client content.
  - **A new protocol version** was rejected while no app exists. Instead, v1's `Send` frame gains
    four optional blocks behind new flag bits. Unknown bits stay refused, and each block appears
    only with its flag, in a fixed order, so there is still one encoding per frame.
  - **A stamp that names the sender** was rejected: it would store the sender with the envelope in
    the clear (threat model §1, "never stored with the envelope"). It is a MAC over the accounts
    instead.
  - **A deadline in a server-written envelope header** was rejected: Iggy rebuilds its index from
    record metadata, without opening envelopes. The deadline goes into the records instead (sealed
    format 5).
  - **A new Iggy record kind for dropped entries** was rejected as unnecessary: an expired
    entry's key is punctured, so replay leaves it out (punctured slots are absent), and the
    deadline in the metadata re-drops anything a crash left unpunctured.
- Decision:
  - **Frame:** `ACCESS 0x04` (16-byte key), `REQUEST 0x08`, `FRANKED 0x10` (32-byte commitment),
    `EXPIRES 0x20` (`u32` seconds, 1 to 30 days). Access or request, never both, and neither on a
    shared body; a request is never an MLS commit. Reasons 10 (access required) and 11 (invalid
    request) are defined here and enforced in M4.
  - **Stamps:** envelopes for another account are stored as `stamp ‖ envelope`, with a MAC by the
    franking key over the key ID, commitment, time, sender and recipient accounts (zeros where
    unknown or shared). The sender's own devices are not stamped. One allocation per stamped
    envelope; unfranked sends are unchanged.
  - **Reserved prefix:** `F5 53 42` covers system frames, stamps and any later server format.
  - **Deadlines:** `StoreRequest::expires_after`, kept by every mailbox:
    - memory: per entry;
    - SurrealDB: `exp` with an index;
    - Iggy: in the store metadata and the relocated slots (format 5; 3 and 4 still read), carried
      over node links (wire 2) and by the re-driver.
    Fetch skips expired entries, and the sweep deletes them (Iggy punctures their keys).
  - **Keys:** `[delivery] franking_key` and `[api.send] franking_key` (+ `previous_franking_keys`
    for reports), required in staging and production. Without a key a franked send is refused as
    unavailable.
- Evidence (Apple M5 Pro, macOS 27.2.1):
  - the stamp's known answer, recomputed with Python's `hmac` and `hashlib`;
  - stamps bound to key, sender, recipient, time and commitment; own devices unstamped; shared
    bodies once; sealed without a sender; forged prefixes refused;
  - frame vectors and flag rules, with proptest round trips including hints;
  - deadlines in the memory mailbox, SurrealDB (live) and the Iggy state (unit; the Iggy live
    test runs in CI);
  - fuzz: `franking` 14,180,569 runs, `proto_client_frame` 7,624,430 and `iggy_record` 147,775 in
    30 s each, nothing found.
- Consequences: no new dependency. Iggy's sealed format is 5 and the node-link wire format is 2;
  every node of a cluster runs one build. Two threat-model §1 rows for the owner.

## D-0060 — Prompt 4, milestone 2: order-independent chat state and message status; receipt batching sized by measurement

- Date: 2026-11-16
- Status: accepted; built (report `P04-M2.md`); **gate approved by the owner on 2026-11-16**
- Decided by:
  - owner: group read receipts follow the setting; 24-hour edit and delete windows (D-0058);
  - agent: the semantics below.
- Context: Prompt 4 asks that polls tally the same on every device whatever the arrival order
  ("last vote per voter wins, by a per-voter counter"), proven by property tests; statuses that
  only move forward; batched and coalesced receipts; group aggregation as members come and go;
  and a measured share of receipt traffic in a 1,024-member group.
- Decision:
  - **Convergence by construction:**
    - per-author slots keep the greatest `(counter, value)`: reactions, votes, RSVPs, edits;
    - shared chat state takes the greatest `(time, author, message ID)`: pins, timer, policy;
    - every state is a function of the set of operations.
  - **Closing a poll fixes its result:**
    - the author's close lists each voter's counter as the author saw it;
    - only those votes count afterwards, so a late vote cannot make devices disagree;
    - closes by others, or naming another poll, are dropped.
  - **Edit and delete windows** are judged from the messages' own times, never from arrival.
  - **Status:** each recipient's greatest receipt. A group's audience is fixed at send time;
    members who leave are dropped, and joiners are never counted.
  - **Batching window:** 1 s, and **10 s in groups above 32 members**, chosen from the load test
    below. Every device that saves a message sends a delivered receipt, which keeps "at least
    one device" exact.
- Evidence (Apple M5 Pro, macOS 27.2.1, release build):
  - property tests, 512 cases each, two random orders with random repeats: polls (with closes,
    forged closes and invalid votes), reactions and RSVPs, edits and deletes, pins, timers and
    policies, and statuses (forward only);
  - a broken merge ("the last arrival wins") fails at once;
  - known cases: a closed poll, group ticks as members leave and join, a receipt lifting a failed
    message, 200 unread messages giving one read receipt, splitting above 512, the setting off.
  - **Load test** (`tests/e2e/tests/receipts_load.rs`): the real coalescer drives the real send
    path. Setup: 1,024 members with 2 devices each; 60 messages in an hour; 20 % of devices offline
    and catching up; 3 chat openings per member. Receipt share of all envelopes:

    | Traffic | Window | Delivered from | Receipts |
    | --- | --- | --- | --- |
    | Steady, random authors | 1 s or 10 s | every device | 72.6 % |
    | Steady, random authors | 1 s or 10 s | primaries only | 62.6 % |
    | Bursts of two people chatting | 1 s | every device | 65.9 % |
    | Bursts of two people chatting | 1 s | primaries only | 51.0 % |
    | Bursts of two people chatting | **10 s** | **every device** | **47.2 %** (chosen) |
    | Bursts of two people chatting | 10 s | primaries only | 34.3 % |

    Receipts go to each author only (the prompt's rule), so they batch only across one author's
    messages, and "read up to here" saves little in a big group whose messages have many
    authors (9,624 read receipts for 47,360 messages read in the chosen case).
- Consequences: no new dependency. Large groups see receipt envelopes close to half of all
  traffic. Delivered receipts from primaries only would save another 13 points, at the cost of
  "delivered" waiting for the primary; this is left to the owner (P04 gate) and to Prompt 5's
  group tiers.

## D-0059 — Prompt 4, milestone 1: the encrypted content schema (`crates/content`), never linked by a service

- Date: 2026-11-16
- Status: accepted; built (report `P04-M1.md`); **gate approved by the owner on 2026-11-16**
- Decided by: agent, under the owner's plan (D-0058) and standing instruction (Proton-level bar)
- Context: Prompt 4 asks for the content inside the encrypted payload, "specified so future apps
  interoperate exactly": protobuf, versioned, tolerant of unknown fields, never decoded by the
  server, with byte-exact vectors and a compatibility suite.
- Options considered:
  - **Types generated at build time** (`prost-build` with `protoc`) was rejected. It needs
    `protoc` on every build machine and puts generated code out of review. Instead, `prost`
    types are written by hand, field for field, as `crates/proto` already does. The `.proto` file
    is the specification, and an independent compiler proves the two agree.
  - **Signal's single `DataMessage` with every part optional** was rejected in favour of `oneof`
    kinds: a message is exactly one thing (a message, a reaction, an edit…), which makes
    validation and app code unambiguous.
  - **UTF-16 offsets for spans** (Signal) were rejected in favour of UTF-8 bytes:
    one unambiguous unit, checkable on character boundaries.
- Decision:
  - **Layers:**
    - the session layer's ciphertext;
    - a padded `Plaintext` (`0x80 0x00*` to a multiple of 160 bytes);
    - `Plaintext { content bytes, franking key }`;
    - `Content` (version, required version, message ID, time, profile key, and one body: data,
      receipt, typing, sync or request response).
  - **Franking commitment:** `HMAC-SHA256(franking_key, "songbird.v1/franking\0" || content)`
    over the exact content bytes. The server stamps it (M3); a report submits the bytes and the
    key (M5).
  - **Validation after decoding:** every list, string and ID bound written in the `.proto`, with
    sizes checked before decoding. Unknown fields, kinds and enum values are accepted, so a newer
    writer is never refused. `required_version` drives "update to see this".
  - **Message IDs:** 16 random bytes per message; (author, ID) deduplicates resends.
  - **The server never decodes content:** no service or server crate may depend on
    `songbird-content`, enforced by a test over every manifest.
  - **`Debug` prints type names only** (invariant 6 in apps too).
- Evidence (Apple M5 Pro, macOS 27.2.1):
  - 16 tests in `crates/content`: padding, franking known answer (recomputed with Python's
    `hmac`), bounds, a newer writer's fields at three depths, unknown kinds and enums, the
    manifest check, and property tests;
  - **33 vectors** in `vectors/v1/vectors.json`. Their protobuf JSON is written by hand
    (`make_json.py`) and their hex comes from the Rust types. `tools/content-vectors` (protox
    0.10.0 and prost-reflect 0.16.5, outside the workspace) compiles `content.proto` and
    encodes each JSON to exactly that hex, with no unknown field on decoding: **33 of 33**. With
    one field retyped (`sint32` to `int32`) it fails at once;
  - fuzz `content`, 60 s: 7,892,926 runs, nothing found.
- Consequences: no new dependency in the workspace (`prost`, `aws-lc-rs`, `thiserror`); the tool
  brings `protox` and `prost-reflect` outside it. Apps generate their types from
  `content.proto`, and attachment pointers are extended by Prompt 6.

## D-0058 — Prompt 4: the plan, and the owner's decisions it needed

- Date: 2026-11-16
- Status: accepted (owner, 2026-11-16)
- Decided by: owner (each answer below), on the agent's plan `docs/reports/P04-plan.md`
- Context: Prompt 4 leaves group read receipts to the owner (the open decision above); its
  message-request rule changes how identified sends are admitted (PROTOCOL §3.1); blocks and the
  request policy are account-wide changes (D-0052); edit and delete limits are product choices.
- Decisions:
  1. **Plan agreed:** five milestones on one branch and one PR (the owner's request for speed):
     M1 the content schema (`crates/content`); M2 convergence and message status; M3 franking
     and disappearing envelopes; M4 message requests, blocking, rate limits per conversation
     type, broadcast lists; M5 reporting and the Prompt 4 gate.
  2. **Group read receipts follow the read-receipt setting**, reciprocal, as in Signal.
  3. **Contact gate:** every send to another account carries that account's access key (the
     account is open, or the key is in the send) or goes as a message request: rate-limited,
     franked, blockable. Blocking rotates the profile key (a client rule).
  4. **Blocks and the request policy:** any listed device may tighten them (block, refuse
     requests); only the primary may loosen them (unblock, accept requests again). Pending
     devices change nothing.
  5. **Edit window and delete for everyone: 24 hours each**, as in Signal.
- Consequences: identified sends between accounts need the access key from Prompt 4 on, so every
  account should publish a profile (with its access key) at registration; apps must handle the new
  refusal reason by sending a request or fetching the new profile key.

## D-0057 — Key transparency on Meta's akd (supersedes D-0055's own log)

- Date: 2026-11-16
- Status: accepted; built (report `P03-akd.md`, PR #55); **approved by the owner on 2026-11-16**
  ("Approve D-0057"), with the corrected supply-chain cost; supersedes D-0055's own log
- Decided by:
  - owner: adopt `akd` now ("we can use akd now", 2026-11-16);
  - agent: the integration below.
- Correction to D-0055: `akd` 0.13 with the features it needs adds **27 crates to the audit
  backlog** (cargo-vet exemptions), not the 12 measured with its defaults. Two things were
  missed:
  - its `public_auditing` feature is required to compile (it imports `akd_core::proto`
    unconditionally) and brings protobuf code generation at build time (`protobuf-codegen`,
    `regex`, `which`, `tempfile`);
  - it brings a second curve25519/Ed25519 stack (`curve25519-dalek` 4.1.3, `ed25519-dalek`).
  Imported audits cover seven of the new crates. The licences are permissive. The `public_tests`
  helpers (MPL-2.0 `colored`) are not used, so the licence policy is unchanged.
- Decision:
  - **Storage**: akd's `Database` on SurrealDB (`crates/akd`). Records are in `akdrec` by binary
    ID; value states are in `akdval` by (label, epoch) with the label indexed. Each `batch_set`
    is one transaction with the Azks record last. The retrieval rules match akd's in-memory store.
  - **Configuration**: WhatsApp v1. The VRF key comes from the secrets store (worker
    `kt_vrf_key`, api `[api.kt] vrf_key`).
  - **Labels**: `kind || account`, deterministic, so each account has one label per kind and
    everyone is shown the same value.
  - **Values**: `HMAC(salt, context || kind || raw)`, with a random per-account salt given to
    whoever asks and deleted with the account. This keeps deletion unlinkable, because `akd`
    0.13 cannot tombstone. A different salt cannot match the published value.
  - From the security review: the first build put the salt in the label. A server could then
    publish a second label for an account and show contacts a different key than the owner saw.
  - **Writer**: the worker publishes one epoch per sweep from the generation-driven pending list
    (D-0055's mechanism kept). **One writer is enforced by the store**: an epoch commits only from
    the one before it (a compare and swap on `akdhead` in the epoch's transaction). Rollouts run
    several workers.
  - **Readers**: `api` uses akd's read-only directory, opened lazily. It serves keys, signed
    heads (log key) and lookup, history (newest 64) and audit (at most 1,000 epochs) proofs in
    akd's protobuf.
  - **Removed**: the own RFC 9162 log (`crates/kt`) and its tables. The fuzz target `kt` now
    covers akd's proof decoding.
- Evidence:
  - `akd_live`: epochs published and read by a separate reader; lookup, history and audit
    verified with akd's client checks; refused under another label, root or VRF key and for a
    rewritten history; the store's semantics;
  - `kt_live` (pending and published);
  - `clients_verify_the_transparency_log` over HTTP;
  - `gate_p03`;
  - fuzz `kt`.
- Consequences: 27 new exemptions; protobuf generated at build time; a VRF key and a log key for
  the secrets store. No external auditor yet.

## D-0056 — Prompt 3, milestone 7: GDPR export, deletion across every Prompt 3 store, inactivity deletion; the Prompt 3 gate

- Date: 2026-11-15
- Status: accepted; built (report `P03-gate.md`, PR #54); **the Prompt 3 gate approved by the owner
  on 2026-11-16**
- Decided by:
  - owner: the inactivity period, user-chosen from 6, 12 or 24 months with a default of 12 and
    a warning first (D-0047);
  - agent: the design below.
- Decision:
  - **Export** by the primary only (as deletion, D-0052): one JSON document of every registry
    store. Derived secrets (the PIN and username-key verifiers) are reported as present, not
    given out. Sealed push registrations are reported as present. What cannot be attributed to
    the account is listed with its retention.
  - **Deletion**: the existing outbox job extended to avatar objects; the registry deletion
    extended to passkeys, avatars and link tokens. Profile, PIN, device list and transparency
    salt go with the account row; the job verifies all of it.
  - **Inactivity**:
    - "use" is any signed `api` request, recorded at most daily through a keyed mark in
      `valkey-hot`;
    - warnings are wake-up pushes a month and a week before the end, which make the app
      reconnect;
    - at the end, the same deletion as a user's own.
- Evidence: `an_account_is_exported_then_deleted_from_every_prompt_3_store` and
  `inactivity_warns_a_month_and_a_week_before_then_deletes` (`tests/e2e/tests/gate_p03.rs`,
  against SurrealDB, `RustFS` and both Valkeys). The Prompt 3 gate is in `P03-gate.md`.
- Consequences: none new beyond the fields listed in the threat model row. Inactivity is
  measured from `api` use, so apps must call `api` at least daily while in use.

## D-0055 — Prompt 3, milestone 6: key transparency as Songbird's own RFC 9162 log; akd recorded as the upgrade path

- Date: 2026-11-15
- Status: accepted; built (report P03-M6, PR #54); **gate approved by the owner on 2026-11-16**. The
  owner's answer on the choice of log: **"we can use akd now"**, so `akd` replaces the own log
  (D-0057, next); this log stays the interim and the test reference until then.
- Decided by: agent (rest of Prompt 3 in one pass), for the owner to confirm
- Options and evidence:
  - **Meta's `akd` 0.13.0** (MIT/Apache-2.0, used by WhatsApp): a verifiable map with VRF-private
    labels, non-membership and history proofs. It adds **12 crates** to the tree (`akd`,
    `akd_core`, `async-recursion`, `ed25519-dalek`, `ed25519`, `protobuf`, `sha2`, …), so a
    second Ed25519 and SHA-2 stack. It needs its async `Database` trait implemented on
    SurrealDB, a VRF key with its own lifecycle, and epoch publishing. Weeks of integration.
  - **An own RFC 9162 log**: about 500 lines, aws-lc-rs only, proofs checkable by any CT
    library. It is a log, not a map: no non-membership proofs, and a server could withhold an
    account's newest entry from one reader (but not rewrite history without a detectable fork).
- Decision (recommended): **the own log now, behind the same endpoints, with `akd` as the
  upgrade** when non-membership and label privacy are worth its integration.
  - The log covers identity keys, device lists and usernames.
  - Subjects are salted HMACs, so deleting an account's salt leaves its entries unlinkable
    (GDPR), while the log stays append-only.
  - Logging is driven by a generation bumped in each change's transaction and reconciled by the
    worker.
  - Appends are serialized on the head row; only perfect-subtree hashes are stored.
  - Heads are signed by a dedicated log key at serving time.
- Evidence:
  - the CT reference roots (independently recomputed; the size-8 root is the published value);
  - every inclusion and consistency proof up to 70 leaves, with tampering refused;
  - a forked log detected;
  - 160 concurrent appends over 8 connections yield one consistent tree;
  - logging once per change; deletion unlinks;
  - a client's checks over HTTP;
  - fuzz `kt`.
- Consequences: new crate `songbird-kt`; `[api.kt]` with a log key for the secrets store. No
  external auditor yet (a later operational decision).

## D-0054 — Prompt 3, milestone 5: encrypted profiles, avatars and sealed sender behind a flag

- Date: 2026-11-15
- Status: accepted; built (report P03-M5, PR #54); **gate approved by the owner on 2026-11-16**
- Decided by: agent (rest of Prompt 3 in one pass, at the owner's request)
- Decision:
  - **Profiles.** One opaque blob encrypted by the client under its profile key, at most 8 KiB,
    whose version must grow. Avatars go to RustFS (encrypted, at most 512 KiB, random ID); only
    an account's current avatar is served, and replaced ones are swept after an hour.
  - **Unidentified-access key.** `HKDF-SHA256(salt "songbird.v1", profile key, info
    "unidentified-access")[..16]`, stored with the profile, with an "anyone may send" flag.
  - **Sealed sends** (`PUT /v1/messages/sealed`):
    - unsigned, authorized by the XOR of the closed recipient accounts' keys, compared in
      constant time;
    - no MLS commits;
    - throttled per IP range and per recipient account;
    - the send path is entered with a sentinel sender that no device has.
  - **Sender certificates.** Ed25519 by a dedicated certificate key (not the system key, so
    rotating either does not touch the other), carrying the account, device, device identity key
    and expiry; lifetime 24 hours.
  - **Off by default** (`[api.profiles] sealed_sender`). Prompt 12 verifies it before it is
    switched on.
- Evidence:
  - the certificate vector (`certificate_vector`), cross-checked with OpenSSL 4.1;
  - live tests (`profile_live`; `profiles_certificates_and_sealed_sends`: versions, fetch,
    certificates, sealed with the right, wrong, missing or combined keys, open accounts, the
    device check, the flag off);
  - fuzz `profile`.
- Consequences: new settings `[api.profiles]` and a certificate key for the secrets store. No new
  dependency.

## D-0053 — Prompt 3, milestone 4b: two-step PIN and passkeys as second factors for linking; multiple accounts per installation

- Date: 2026-11-15
- Status: accepted; built (report P03-M4b, PR #54); **gate approved by the owner on 2026-11-16**
- Decided by:
  - owner: the PIN as Argon2id + pepper + lockout, at least 6 digits (D-0047); Songbird's own
    minimal WebAuthn verifier (2026-11-15);
  - agent: the design below.
- Decision:
  - **Where the factor applies.** Once an account has a PIN or a passkey, a link request must
    carry one. This is the step a QR-scan phisher cannot complete. Recovery (Prompt 10) will
    require the same.
  - **PIN.** 6 to 12 digits, Argon2id under a pepper derived from the key directory's secret.
    - Every attempt is spent in the account row's transaction before it is checked, so parallel
      guesses cannot exceed the limit.
    - 5 free attempts, then locks of `60 s · 2^(k-1)` up to a week; unusable after 20 until the
      primary sets a new PIN.
    - The comparison is constant-time.
  - **Passkeys.** Songbird's own verifier (about 400 lines, fuzzed): ES256 and EdDSA; no
    attestation trusted; user verification required by default; signature counters
    compare-and-swapped. Registration takes a single-use challenge. The link assertion's
    challenge is derived from the link transcript, so it needs no server state and cannot be
    replayed onto another link.
  - **Only the primary** manages factors.
  - **Multiple accounts.** Each account on an installation is its own account on the server, with
    nothing shared. A shared APNs token links them at the push service; this is documented, and
    per-account registrations are used where the platform allows.
- Evidence:
  - the W3C WebAuthn Level 3 test vectors (ES256 with no attestation, Ed25519 with packed
    attestation) pass, with their refusals;
  - `racing_pin_guesses_never_exceed_the_free_attempts` (40 parallel guesses: 4 checked);
  - live HTTP tests for PIN lockout, passkey linking and account isolation;
  - fuzz `devices` (now including WebAuthn).
- Consequences: no new dependency (`serde_json` is added to `songbird-keys` from the workspace).
  `[api.keys.devices]` gains PIN and WebAuthn settings, and passkeys stay off (503) until
  `rp_id` is set.

## D-0052 — Prompt 3, milestone 4: QR provisioning, linking with a confirmation the server cannot forge, and a signed, versioned device list

- Date: 2026-11-15
- Status: accepted; built (report P03-M4, PR #52); **gate approved by the owner on 2026-11-15**
  ("Approve both"), with its four threat-model rows
- Decided by: owner for scope (M4 split: PIN, passkeys and multiple accounts in M4b, 2026-11-15)
  and the limit (primary + 5, D-0047); design by agent under the owner's standing instruction
  (Proton-level bar)
- Context: Prompt 3, "Devices": QR provisioning through a short-lived channel that sees only
  ciphertext; a signed, versioned device list the server refuses to roll back; device limits;
  removal with "device list changed" frames and a hook for Prompt 5's MLS removal.
- Options considered:
  - Signal's model (the primary sends the account identity private key to the new device) was
    rejected: every linked device could then sign device lists. Here only the primary holds the
    account identity key, and every device has its own identity key (D-0048).
  - Linking authenticated by the token alone was rejected. The server sees the token in the link
    request, so it could link keys of its own. The new device also MACs its keys under a
    confirmation key that only the sealed provisioning message carries. The primary checks the
    tag before vouching for the device.
  - An unsigned list kept by the server was rejected: the server could add devices.
  - The server notifying contacts was rejected: it keeps no social graph (sealed sender comes in
    M5). Only the account's own devices are notified; contacts learn through the send path's
    device check and list fetches.
- Decision:
  - **Provisioning channel** in `valkey-hot`: a 128-bit bearer ID under a keyed hash; one message
    of at most 4 KiB, written once, read once (long poll up to 25 s), gone after ten minutes.
    Sealing is client-side (`songbird_keys::provisioning`: X25519, HKDF-SHA256, AES-256-GCM); the
    server never holds a provisioning key.
  - **Link tokens**: 256-bit, hash stored, single use, ten minutes, primary only. A token
    reserves a server-chosen device ID and counts toward the limit while outstanding.
  - **Link request**: both new keys proven (Ed25519 and XEdDSA) over a transcript binding the
    token, the device ID and the server, plus the confirmation tag. The identity key is fixed at
    link time.
  - **Pending devices**: a linked device authenticates at once, but is outside the send check
    and its keys are not served until a list signed by the account identity key names it
    (`Directory::with_pending`; key fetches skip it).
  - **The device list**: binary, at most 16 entries, Ed25519 by the account identity key over a
    domain-separated body, versions strictly increasing. The server checks the signature, the
    account, the limit, the version, and that every entry matches an enabled device's stored keys
    with the right primary flag. Devices left out are disabled in the same transaction, and a
    `DeleteDevices` outbox job deletes them from every store as account deletion does.
  - **Removal**: by a list, or a linked device removing itself; never the primary (nor a legacy
    first device without the flag).
  - **Account-wide authority** (found by the security review): before M4 every account had one
    device, so `DELETE /v1/account`, usernames and invites never asked which device called. Now
    **only the primary deletes the account** (checked in the deletion's transaction), and **a
    pending device changes nothing account-wide** (usernames, the username key and link,
    invites). Otherwise a device linked by phishing a QR scan could delete the account
    irreversibly before the primary removes it. Listed linked devices keep the account-wide
    changes they had (M4b's second factors may narrow this).
  - **Device limit** under races: every change to an account's devices writes the account row
    in its transaction, so concurrent changes conflict and retry.
  - **Notices**: `DeviceListChanged` (system notice kind 1, signed by the system key) to the
    account's other devices on link, list and removal.
  - The MLS removal hook for Prompt 5 is the `DeleteDevices` job and the list change: removed
    devices are named by the list diff that clients see.
- Evidence (Apple M5 Pro, macOS 27.2.1; compose stack under podman; report P03-M4):
  - `crates/accounts` `devices_live` (6). Among them, **40 concurrent token requests over eight
    connections for a limit of 6 grant exactly 5; without the account-row write all 40
    succeeded**.
  - `services/api` `devices_live` (4): the QR flow over HTTP, every refusal, throttles.
  - `tests/e2e` (2): the notice over a WebSocket and the send check before and after listing;
    removal verified across every store.
  - Unit tests of the formats, proofs, provisioning seal and directory.
  - Fuzz `devices` (60 s, 1,611,017 runs).
- Consequences:
  - Losing the primary means deleting the account until M4b's recovery and a primary transfer
    exist.
  - Until key transparency (M6), a first-time contact trusts the server for the account identity
    key.
  - A registry restore brings back devices removed after the backup; clients refuse the old list
    as a rollback, and the primary must sign again.
  - New settings `[api.keys.devices]` with defaults. No new dependency.

## D-0051 — Prompt 3, milestone 3b: MLS KeyPackages checked by Songbird's own parser, bound to the uploading device, served once

- Date: 2026-11-15
- Status: accepted; built (report P03-M3b); **gate approved by the owner on 2026-11-15** ("Approve
  both"), with its threat-model row
- Decided by: owner (own focused parser over OpenMLS on the server, 2026-11-15); design by agent
- Context: Prompt 3: "Same pattern for MLS KeyPackages (single use, plus a last-resort package)";
  the plan said "parsed and signature-checked with OpenMLS", and the owner split this out of M3
  to evaluate that first.
- Options and evidence: OpenMLS 0.9.2 with `openmls_rust_crypto` resolves to **194 crates, about
  109 new to the tree**, including RustCrypto and libcrux (two more cryptography stacks),
  `bindgen` and `clang-sys` at build time, and `rayon`; a focused parser needs none (Ed25519 and
  X25519 checks already in `songbird-keys`, aws-lc-rs for signatures and SHA-256). Opaque storage
  (size only) would let a device publish packages naming another device.
- Decision (the owner's choice): **Songbird's own parser** (`crates/keys/src/mls.rs`, about 400
  lines, fuzzed) checking RFC 9420's encoding strictly, mls10, ciphersuites `0x0001`/`0x0003`,
  honest keys (init ≠ encryption key), a **basic credential naming the uploading device**,
  capabilities, a current and bounded lifetime (≤ 100 days), and both `SignWithLabel` signatures;
  `last_resort` (extension type 10, as OpenMLS writes it) decides which packages are last resort,
  so no client flag can disagree with the package; storage under `KeyPackageRef`. The credential
  identity is the 16-byte device ID (Prompt 5 maps devices to accounts through the signed device
  list, M4).
  - Proven against OpenMLS: `tools/openmls-vectors` (outside the workspace) makes packages with
    OpenMLS; Songbird accepts its X25519/Ed25519 ones with OpenMLS's own `KeyPackageRef`,
    recognises its last-resort one, refuses its P-256 one, and refuses every single flipped byte.
  - An encoder (`mls::encode`) for clients and tests; the checker accepts what it builds.
  - Storage and claims as M3's prekeys (D-0050): single-use packages claimed by deleting one
    record; expired ones never served and swept; the last-resort one beyond them; the same
    throttles (separate records) and per-target budget; `KeyPackagesLow` (system notice kind 3).
  - No new dependency.
- Evidence (Apple M5 Pro, macOS 27.2.1; compose stack under podman; report P03-M3b):
  `mls_vectors.rs` (OpenMLS packages; every flipped byte); `mls` unit tests (minimal varints,
  `SignContent`, encode/check); `crates/accounts` live (single use, expiry, last resort, bounds,
  deletion; **400 concurrent claims over eight connections, two rounds: each package served
  once, none twice, none lost**); `services/api` `keys_live` (bound to the device, served once,
  every refusal); fuzz `keypackages` (60 s, 2,041,036 runs).
- Consequences: the server accepts only X25519/Ed25519 ciphersuites until Prompt 5 decides on a
  post-quantum one (issue #24); the allow-list is one constant to extend. Clients must still
  validate KeyPackages fully.

## D-0050 — Prompt 3, milestone 3: the PQXDH key directory; XEdDSA and ML-KEM-1024 checked on upload; one-time prekeys claimed exactly once

- Date: 2026-11-15
- Status: accepted; built (report P03-M3); **gate approved by the owner on 2026-11-15** ("Approve
  both"), with its two threat-model rows
- Decided by: owner for scope (M3 split: MLS KeyPackages in M3b) and the post-quantum format
  (ML-KEM-1024 only); design by agent under the standing instruction (D-0041)
- Context: Prompt 3's key directory: per device an identity key, a signed prekey, a last-resort
  post-quantum prekey, one-time EC and post-quantum prekeys as libsignal's PQXDH needs; one-time
  prekeys claimed atomically and never handed out twice; refill signals; signature validation;
  exhaustion protection (rate limits per requester and per target). Its gate: concurrency tests
  that prove no one-time prekey is ever served twice under parallel claims.
- Owner's decisions (2026-11-15): **split M3**, MLS KeyPackages (and the OpenMLS question) in
  M3b; **ML-KEM-1024 only** (type `0x0A`, the NIST standard), not libsignal's default
  pre-standard Kyber1024 (`0x08`).
- Decision:
  - **Formats are libsignal's** (X25519 `0x05 || u`, ML-KEM-1024 `0x0A || ek`, XEdDSA over the
    serialization), so a PQXDH implementation reads them unchanged.
  - **XEdDSA implemented from libsignal's code and specification** (D-0047), in `crates/keys`:
    libsignal and Songbird agree byte for byte (same public key from a private key, the same
    signature for the same randomness) and each verifies the other's signature. Stricter than
    libsignal in one place: `s` must be canonical (libsignal reduces any `s` below 2^253), so a
    signature has a single encoding; honest signers are unaffected.
  - **Every key checked before storing**: X25519 keys honest (canonical, on the curve, prime
    order); ML-KEM keys pass FIPS 203's modulus check. Found while building: **aws-lc-rs 1.19
    accepts an encapsulation key with a coefficient ≥ q**, so the check is ours, with a test
    that asserts aws-lc-rs's behaviour (as M1's for its Ed25519 identity-point forgery).
  - **The identity key is set once per device** and never replaced; a new identity is a new
    device (M4's signed device list, M6's key transparency).
  - **Claims**: one transaction-free delete per attempt, `DELETE ONLY otpk:[device, id] RETURN
    BEFORE`, among up to 16 random candidates: whoever deletes the record gets it; a racing claim
    gets nothing or loses the write conflict and tries another. Proven by the gate test (400
    concurrent claims over eight connections, three rounds: every one-time key served once,
    none twice, none lost), whose power was checked by a deliberately non-atomic claim (read,
    then delete): it served a key twice and the test failed at once.
  - **Exhaustion**: fetches 240 an hour per requesting account (burst 60) and 1,200 per IP range;
    one-time claims 60 an hour per target account across all requesters (burst 30), beyond
    which fetches answer with the last-resort key only, leaving the one-time keys for later.
  - **Refill**: a device left below 10 one-time keys of either kind gets a system notice, kind 2
    `PrekeysLow` (`ec u16 | kem u16`), signed by the system key (D-0044) and sent through the
    send path `api` already links, at most once an hour (a keyed one-hour mark in
    `valkey-hot`). `Submit` gains `system` for it. The system key is optional configuration:
    without it (or without `[api.send]`) clients rely on `GET /v1/keys`.
  - **Deletion**: an account's devices' one-time prekeys are deleted with it and counted by the
    worker's verification.
  - Moved from the plan's M3 row: the send path's `stale` list (D-0026) needs device-list
    versions, which M4's signed device list brings.
  - No new dependency (`curve25519-dalek` and aws-lc-rs's ML-KEM, both in the tree).
- Evidence (Apple M5 Pro, macOS 27.2.1; compose stack under podman; report P03-M3): the gate test
  above; `crates/keys` XEdDSA (tampering, a non-canonical `s`, dishonest keys) and ML-KEM tests;
  `xeddsa_vectors.rs`; `crates/proto` key formats (strict decoding, the longest upload);
  `crates/accounts` live (identity once, bounds, duplicates, last-resort fall-back, deletion);
  `services/api` `keys_live` (4) and `keys` unit test (every kind of tampering refused);
  `tests/e2e` `a_device_low_on_prekeys_is_told_once`; fuzz `prekeys` (60 s, 641,996 runs).
- Consequences: a client stack must speak ML-KEM-1024 (libsignal's `mlkem1024` feature, if a
  client uses libsignal). Sessions started after a target's one-time budget is spent use the
  last-resort key (no one-time X25519 key): the PQXDH spec's degraded but defined mode.

## D-0049 — Prompt 3, milestone 2: unique usernames as Ristretto hashes with poksho proofs, a username key that never confirms existence, resettable links

- Date: 2026-11-15
- Status: accepted; built (report P03-M2); **gate approved by the owner on 2026-11-15** ("Approve
  both"), with its four threat-model rows
- Decided by: owner for the product choices (below); design by agent under the standing
  instruction (D-0041)
- Context: Prompt 3: "Usernames are changeable and found only by exact match. Evaluate
  libsignal's username scheme (the server stores a hash plus a proof, never the username
  itself) and adopt it unless a recorded reason says otherwise. Username lookups are
  rate-limited per account and per IP range", plus WhatsApp's username key. D-0047: implement
  Signal's protocols, do not link libsignal.
- Owner's decisions (2026-11-15):
  1. **Unique handles**, one person per name, as WhatsApp's. The owner first chose Signal's
     `nickname.NN`, then asked how other companies and Proton would do it, and chose unique
     handles "built Signal-grade underneath". The reasons, as put to the owner: the
     discriminator buys little privacy (the hash cannot be salted, and two digits multiply a
     guess by about 99), invites look-alike impersonation (`radu.42` and `radu.24`), and Discord
     dropped discriminators in 2023 because people could not remember them; the username key
     (WhatsApp's answer to enumeration) presumes unique names; WhatsApp switchers expect them.
  2. **A missing or wrong username key answers exactly like "not found".**
  3. **Resettable username links** are built.
- Recorded reason for departing from libsignal's scheme: with unique handles there is no
  discriminator, so libsignal's hash (three generators over nickname, discriminator and a
  SHA-512 scalar) and its statement do not apply. Songbird keeps the construction and changes
  only what the format forces:
  - `hash = s·G`, `s = SHA-512("songbird.v1/username\0" || lower-cased name) mod l`, `G` squeezed
    from libsignal's SHO under a Songbird label (nobody knows its discrete logarithm);
  - the claim proof is a standard **poksho** proof (poksho's label, statement encoding,
    transcript and nonce derivation) of `hash = s·G`.
- Evidence of compatibility (libsignal at commit `8be00c2`, AGPL, built only in a scratch tool
  outside the workspace, `tools/libsignal-vectors`):
  - Before the format changed, this implementation with libsignal's own constants reproduced
    libsignal's username hashes and proofs exactly: 12 of 12 (the SHO sequence, six names with
    hash and proof at fixed randomness, five more hashes), proof nonces included.
  - After: `Sho` matches libsignal's published vector and a longer sequence (tests); libsignal's
    poksho produces, for Songbird's statement and randomness, the same generator, hash and proof
    bytes as Songbird, and verifies Songbird's proof.
- Design:
  - **Format:** 3 to 32 ASCII letters, digits, `_`, `.`; starts with a letter; no `..`, no final
    `.`; unique in lower case. ASCII only (no look-alike letters from other scripts).
  - **Claims** (`PUT /v1/username`): proof checked, reserved names refused by hash, one
    transaction (racing claims conflict and retry); the previous name is **held 30 days**,
    naming no account, so nobody can grab it to pose as its owner; the link goes. Every attempt
    spends a per-account budget (2 an hour, burst 5), so probing which names are taken is slow.
  - **Lookups** (`POST /v1/username/lookup`, signed; the hash in the body, never a URL): exact
    match; 120 an hour per account, 600 per IP range; one answer, 404, for unknown, held, key
    missing, key wrong and budget spent; the registry reads the same rows whether or not the
    name exists; a keyed lookup always runs one Argon2id check (against a dummy verifier when
    nothing is to be checked) and always makes one atomic check-and-spend of the name's guessing
    budget (a single Lua step, so concurrent guesses cannot share a token; found by the review).
    An account being deleted is found by nobody.
  - **Username key:** 4 to 10 digits; `salt || Argon2id(19 MiB, t = 2, secret = pepper)`; the
    pepper and the throttle key by HKDF from `[api.usernames] secret` (secrets store). Key
    guesses that find nothing: 1 an hour per username across all requesters, burst 10.
  - **Links:** the server stores up to 256 bytes of ciphertext under a new random 16-byte handle
    per upload (a reset), deleted with a username change or the account; it never sees the key.
  - **Deletion:** account deletion holds the username (no account named) and deletes the link;
    the worker's verification counts both; the worker sweeps holds that ended.
  - No new dependency: `curve25519-dalek` (D-0048) with its default features still off; `argon2`
    (D-0048) now also in `api`.
- Evidence (Apple M5 Pro, macOS 27.2.1; compose stack under podman; report P03-M2):
  `crates/keys` username tests (rules, tampering, a non-canonical scalar, case) and vectors;
  `crates/accounts` live: unique, held, swept, 16 racing claims with one winner, keys, links,
  deletion (3 of 3 runs); `services/api` live `usernames_live` (6), including keyed lookups at
  the production Argon2id cost taking the same time whether or not the name exists (means
  0.1916 s against 0.1926 s in a debug build, ratio 0.995); fuzz `username` (60 s, 653,381 runs,
  nothing found).
- Consequences: the server holds username hashes, which anyone can test guesses against; a
  common name is found by trying it (recorded in the threat model). Name disputes and
  impersonation by people are an abuse process (Prompt 11). Key transparency (M6) will publish
  username hash to identity key, so a recycled name shows a new key.

## D-0048 — Prompt 3, milestone 1: registration with Argon2id proof of work, honest keys only, invites that record no social graph

- Date: 2026-11-15
- Status: accepted; built (report P03-M1); **gate approved by the owner on 2026-11-15**, with
  its four threat-model rows
- Decided by: agent, under the owner's standing instruction (D-0041) and the Prompt 3 decisions
  (D-0047)
- Context: Prompt 3 asks for accounts without phone numbers, an Argon2id proof of work "tuned so
  a phone solves it in a few seconds", per-IP-range throttles, and (D-0038) an invite-only launch.
  Until now accounts were created only through `api`'s admin link (D-0036); D-0018 left open
  whether the device authentication key stays separate from the identity key.
- Decision:
  - **Keys.** An account has an **account identity key** (Ed25519, aws-lc-rs; it will sign the
    versioned device list in M4 and is what users verify and key transparency publishes, as
    WhatsApp's account signature key is). Each device keeps a separate **authentication key**
    (answers D-0018: a transport credential, rotatable without touching identity, never used end
    to end) and, from M3, its own device identity key for PQXDH. The server draws account and
    device IDs.
  - **Only honest public keys.** Every Ed25519 key the server stores must be the canonical
    encoding of a prime-order point (`crates/keys`, on `curve25519-dalek`). Found while building:
    aws-lc-rs 1.19 accepts a signature under the identity point for any message (`R = sB`), and
    with it anyone could authenticate as a device registered with that key. The admin link now
    refuses such keys too.
  - **Proof of work** (`crates/pow`): stateless challenges (51 bytes, HMAC tag from the
    registration secret, 10-minute life, single use by burning the nonce in `valkey-hot`);
    `solutions` strictly increasing counters, each an Argon2id(v1.3, `m`, `t`, p = 1) output with
    `bits` leading zeros. Several easy solutions instead of one hard one keep a phone's time
    predictable. Defaults 16 MiB, t = 1, 4 bits, 8 solutions (128 evaluations). The server checks
    everything cheap first (length, throttles, tag, age, keys, signatures), burns the nonce, then
    verifies off the runtime with bounded concurrency, stopping at the first failure.
  - **Throttles:** GCRA in `valkey-hot` on Valkey's clock, under HMAC keys of the IP range
    (IPv4 `/24`, IPv6 `/48`, IPv4-mapped folded), per range and deployment-wide, for challenges,
    registrations and refused invite codes. Fail closed.
  - **Invites** (D-0038, D-0047): 120-bit codes (24 Crockford symbols), stored as
    `SHA-256("songbird.v1/invite\0" || code)` with uses and expiry only; one transaction consumes a
    use and creates the account (SurrealDB's write conflict lets one of several racing
    registrations commit; the others retry). Users create single-use codes from an allowance (5,
    configurable); operators create batches with `songbird-admin invites create`. One answer for
    every refused code; revocation by whoever holds the code. Invite-only mode is a setting.
  - **New devices and the directory:** delivery reloads the registry within a second, so a client
    connecting right after registering can be refused (4000). Rather than let unauthenticated
    connections trigger registry lookups on delivery, clients retry 4000 for 10 s after
    registering (`ClientConfig::new_device_grace`; PROTOCOL.md §4.1). Found by the end-to-end
    test.
  - **Privacy Pass, evaluated as a later option:** blind-signed tokens (RFC 9576–9578) would let
    a trusted issuer vouch for "a human passed a check" without linking the check to the account.
    Today there is no issuer to trust and no check other than the proof of work and invites, so
    tokens would add a protocol and a key to rotate for nothing; revisit when the launch opens
    (a token per verified device attestation, App Attest / Play Integrity, is the likely issuer)
    or when proof of work stops deterring bots.
- Dependencies (new to the tree, each with its reason):
  - `argon2` 0.6.0 (RustCrypto, MIT OR Apache-2.0), the prompt's Argon2id; aws-lc-rs has none.
    Default features off (`alloc` only). Brings `blake2` 0.11.0 and `base64ct` 1.8.3 (compiled);
    `password-hash` and `phc` appear in `Cargo.lock` only (optional, not enabled). Contains
    `unsafe` (aligned allocation of the memory blocks, segment views for lanes); read in the
    pinned source. Output checked against the reference `argon2` command (vector in PROTOCOL.md §13).
  - `curve25519-dalek` 5.0.0 (BSD-3-Clause), default features off: point decompression and
    order checks aws-lc-rs does not expose; the library the owner's D-0047 names for XEdDSA and
    the username hash. `curve25519-dalek-derive` (x86-64 backend) and `fiat-crypto` (an optional
    backend, lock only) come with it.
  - All eight are **exempted in `cargo vet`** pending audits (no imported audit covers these
    versions), like the other client libraries (D-0016); audit backlog: argon2 4,022 lines,
    blake2 1,561, base64ct 3,651, curve25519-dalek 38,745.
- Evidence (Apple M5 Pro, 18 cores, 48 GiB, macOS 27.2.1; compose images as pinned, under
  podman; report P03-M1):
  - Argon2id per evaluation (release, one core, median of 41): 4 MiB 1.39 ms, 8 MiB 2.25 ms,
    16 MiB 4.23 ms, 32 MiB 9.08 ms; t = 2 at 16 MiB 8.17 ms. Default parameters: solve over 30
    challenges p10 0.29 s, median 0.48 s, p90 0.76 s, max 0.82 s; verification of all 8 solutions
    31.4 ms. A phone core is several times slower than this Mac's; "a few seconds" there is an
    estimate until the apps exist, and challenges carry their parameters, so retuning needs no
    client release (`cargo run --release -p songbird-pow --example timing`).
  - Tests: `crates/pow` (4, vector), `crates/keys` (4), `crates/proto` registration (5 plus the
    §13 vector test), `crates/accounts` live (4 new: registration, invites valid/expired/used
    up/unknown/revoked, 24 racing registrations for 1 and 5 uses, allowance and no issuer; 3 of 3
    runs), `services/api` live `registration_live` (8: the D-0038 invite cases, guessing
    throttled before any work, quota and revocation, mode off, replay/forgery/wrong work, keys,
    throttles, no configuration), `tests/e2e` `registration` (registered accounts connect and
    talk; a stranger still stops); fuzz targets `registration_request`, `pow_challenge`,
    `ed25519_key` (60 s each: 32.5 M, 14.6 M, 3.4 M runs, nothing found).
- Consequences: delivery is deployable without operator steps for accounts. Four threat-model §1
  rows, approved by the owner on 2026-11-15. Phone timing to measure when the apps exist. A registry restore revives
  invite codes used after the backup until they expire. Per-range throttles count everyone
  behind one carrier NAT as one client (generous numbers, deployment-wide caps behind them).

## D-0047 — Prompt 3: the plan, and the owner's decisions it needed

- Date: 2026-11-15
- Status: accepted (owner, 2026-11-15)
- Decided by: owner (each answer below), on the agent's plan `docs/reports/P03-plan.md`
- Context: Prompt 3 leaves the inactivity period and the inviter link (D-0038) to the owner;
  issue #23 asks the owner how people find each other; and the prompt asks for libsignal's own
  crates, which are AGPL-3.0-only (root `Cargo.toml`, checked 2026-11-15) and not published on
  crates.io by Signal (the crates.io `libsignal-protocol` is an unrelated 2019 crate), while
  `deny.toml` admits permissive licences and crates.io sources only.
- Decisions:
  1. **Plan agreed:** seven milestones, each with its own branch, pull request, report and
     decision: M1 registration and invites; M2 usernames; M3 key directory (the concurrency
     gate); M4 devices, PIN, passkeys; M5 profiles and sealed sender; M6 key transparency; M7
     GDPR and the Prompt 3 gate.
  2. **libsignal: implement the protocols, do not link the library.** The server verifies
     XEdDSA, the Ristretto username hash and proof, and key formats with permissive crates
     (`curve25519-dalek`, aws-lc-rs's ML-KEM), byte-compatible with libsignal, proven by vectors
     generated from libsignal by a tool outside the workspace. The repository licence stays open.
     (The same question returns for the apps.)
  3. **Inactivity deletion:** the user chooses 6, 12 or 24 months; default 12; a warning notice
     before deletion (built in M7).
  4. **Who invited whom: not stored** (D-0038's default); only each account's remaining
     allowance. Abuse is handled on the abusive account.
  5. **Contact discovery (issue #23): none from address books.** People find each other by exact
     username, invite link or QR code; the server holds no address books.
  6. **Two-step PIN:** Argon2id with a per-account salt plus an HMAC pepper held in the secrets
     store (not in the database or backups), at least 6 digits, attempt limits with lockout.
     It stops a database or backup thief, not a fully compromised `api`; hardware guess limits
     are issue #26 (Prompt 10). A server that learns a PIN still cannot add a device unnoticed:
     the device list is signed by the account identity key.
  7. **Device limit until Prompt 11's plans:** one primary and 5 linked devices, configurable.
  8. **Prompt 2's final gate:** the owner asked for a report against the master prompt's
     definition of done; it was written and approved the same day in another session
     (`docs/reports/P02-final.md`, with the two M5 threat-model rows).
- Consequences: Prompt 3 departs from the prompt's "libsignal's own crates" with this recorded
  reason; the vectors from libsignal carry the compatibility proof. No address-book upload
  endpoint will exist.

## D-0046 — The repository moves to the `songbirdchat` organization and becomes public; domain `songbird.chat`

- Date: 2026-11-14
- Status: accepted (owner); done on 2026-11-14: the repository is `songbirdchat/songbird` (GitHub
  Free organization) and **public**.
- Decided by: owner (created the organization `songbirdchat` and registered `songbird.chat`;
  `songbird` and `getsongbird` were taken on GitHub). Organization name matches the domain.
- Decision: the repository's home is `github.com/songbirdchat/songbird`; images are published to
  `ghcr.io/songbirdchat/<service>`. Every reference in the tree points there (`Cargo.toml`
  `repository`, `deploy/ansible/group_vars/all.yml` registry, `deploy/bin/verify-release` default,
  `deploy/proxy` image and its cosign identity, `deploy/ci-runner` registration,
  `scripts/github-setup`, the security-advisory link). `CODEOWNERS` keeps `@countradooku`: it names
  the owner as a person. Reports under `docs/reports` keep the old name as history.
- Consequences:
  - Release signatures are keyless (D-0013): the certificate identity is the workflow path in the
    repository, so `cosign verify` checks `https://github.com/songbirdchat/songbird/...`. No release
    has been made yet, so no signature carries the old identity.
  - Public: anyone can read the code and open pull requests, so CI runs only on GitHub-hosted
    runners (D-0045). Checked on 2026-11-14 before and after: no secret in any of the 136 commits
    (pattern scan for age, PEM, GitHub, AWS, Google and Slack keys; the hits are AWS's published
    example key and PEM templates in tests), and none of the APNs or FCM identifiers. Public with
    it: the runner host's name in D-0039, commit author e-mail addresses, the full design and
    threat model (by intent: security rests on keys, not on secrecy of the design).
  - Write access: the owner (admin) and one collaborator (write) on 2026-11-14.
  - `scripts/github-setup/setup.py` finds the project board through the `ProjectV2Owner` interface,
    which matches an organization as well as a user; the board on the personal account is not
    moved by it (a new one is created under the organization when the script runs).
  - Which names under `songbird.chat` serve clients and proxy links is still open (D-0011).

## D-0045 — CI on GitHub-hosted runners only, for a public repository; self-hosted runners retired

- Date: 2026-11-14
- Status: proposed: implemented on branch `ci/hosted-public` (which also merges D-0039's branch,
  PR 37, for its scripts and the rootless Autobahn option); accepted when the owner merges it.
- Decided by: owner ("i dont have money for that, we must continue locally"; then moved the
  repository to `songbirdchat` and made it public, D-0046; "Yes, rework it" for hosted runners);
  layout by agent.
- Context: D-0039's runners were never merged into `main`, so Prompt 2's pull requests (M2 to M7
  and the send library) ran every `ci` and `codeql` job on GitHub-hosted `ubuntu-24.04` while the
  repository was private. From 2026-11-12 to 2026-11-14 that billed **4,178 minutes** (job start
  and end times, rounded up per job): `ci` on pull_request 1,881 (56 runs), `codeql` on
  pull_request 863, `ci` on push to main 770, `codeql` on push 424, `nightly` 158. The free 2,000
  minutes went, then the overage; at 07:32 UTC on 2026-11-14 every job failed before starting
  ("recent account payments have failed or your spending limit needs to be increased", run
  43571585635). A first version of this decision moved everything to the self-hosted runners.
  The owner then made the repository public. That changes both sides: standard GitHub-hosted
  runners cost nothing for a public repository (the 08:59 UTC nightly, run 43578342236, ran its
  12 jobs on hosted runners after the 07:32 refusals), and anyone can now open a pull request
  whose code, and whose copy of the workflows, would run on whatever runner it names, including
  a persistent self-hosted runner on a shared VPS. GitHub advises against self-hosted runners for
  public repositories. Storage limits stay: Actions cache 13.2 GB against 10 GB (rust-cache 11.6 GB
  in 15 entries, 7.6 GB of it from pull-request branches; image layer caches 1.6 GB in 199
  entries).
- Options considered: self-hosted runners for every job with a same-repository guard (a fork's
  pull request can delete the guard in its copy of the workflow; outside code on a machine that
  keeps state between jobs); self-hosted for scheduled jobs only (`workflow_dispatch` still lets
  any writer run any branch there); GitHub-hosted runners for everything (chosen: free, a fresh VM
  per job, nothing of ours to compromise).
- Decision:
  - **Standard GitHub-hosted runners only**, pinned image `ubuntu-24.04` (the `-arm` variant is
    allowed). No self-hosted runner, no larger runner (billed even for public repositories), no
    `-latest`. The D-0039 runners are not registered for this repository.
  - **Pull requests from forks run CI** like any other: with a read-only token
    (`contents: read`, `persist-credentials: false`), no secrets, and no `pull_request_target` or
    `workflow_run`. Secrets appear only in `release.yml` and `deploy.yml`, which run only on a
    pushed tag or by hand. Approval before an outside contributor's workflows run is a repository
    setting for the owner (recommended: all external contributors).
  - **Triggers:** `ci` (quality bar, compose integration, Autobahn, Semgrep, IaC) on pull requests
    and pushes to `main`, docs-only changes skipped. CodeQL (Rust and Actions, security-extended)
    on pull requests, pushes to `main`, weekly and on demand; it still fails on any finding
    (D-0015) and, outside pull requests, uploads to code scanning, which a public repository has
    for free (the API answered "no analysis found", not D-0015's 403). Container images moved out
    of `ci` into `images.yml`: pull requests that touch `deploy/docker/**` or the workflow,
    nightly at 02:23 UTC, and on demand (six builds of the whole workspace on every push before).
  - **Concurrency everywhere:** a new push to a pull request cancels its older `ci` and `codeql`
    runs; every commit on `main` is checked to the end; `images` and `nightly` runs supersede
    older ones.
  - **Storage inside the free limits:** `Swatinem/rust-cache` saves only on `main` (pull requests
    restore it); image builds use no Actions cache and upload no build record; `junit` and the
    Autobahn reports are uploaded only when the job fails, and nightly fuzz and benchmark
    artifacts are kept 14 days (the default was 90).
  - **Enforced, not remembered:** `cargo xtask workflows` (the first step of `cargo xtask ci
    fast`, `xtask/src/workflows.rs`) fails on a runner that is not a standard hosted Ubuntu image
    (self-hosted, a label list, an expression, `-latest`, a larger runner), on `secrets.` outside
    `release.yml` and `deploy.yml`, on those two gaining a trigger other than a pushed tag or
    `workflow_dispatch`, on `pull_request_target` or `workflow_run`, on an action not pinned to a
    full commit SHA (or a docker action without a digest), on top-level permissions other than
    `contents: read`, and on a workflow without a concurrency group (release excepted). 14 tests,
    one of them over the repository's own workflows; it rejects both `main`'s private-repo layout
    (21 violations under the first version's rules) and the self-hosted layout.
- Evidence: `cargo nextest run -p xtask` (14 passed); `cargo xtask ci fast` on the branch (macOS
  arm64, 2026-11-14): workflow policy, rustfmt, clippy, doctests, rustdoc, deny, audit, vet and
  smoke pass; nextest 357 of 359, the two failures being Linux-only behaviour that fails the same
  way on `main` on macOS (`reuseport_listeners_share_the_port_and_the_connections`: macOS does not
  spread `SO_REUSEPORT` connections, `[0, 0, 0, 128]`; `inv7_bounded_and_validated_input`:
  `ConnectionClosed`); the minute, cache and run figures above from the GitHub API on 2026-11-14.
- Consequences:
  - CI costs nothing while the repository is public. If it goes private again, the free 2,000
    minutes return as the limit and this decision must be revisited before the next pull request.
  - D-0039 is superseded; its scripts stay for a private forge (Forgejo) later, never for this
    public repository.
  - Fork pull requests can spend our hosted time but not our money or secrets; the approval
    setting is the brake on abuse.
  - A broken image from a crate change shows up in the nightly `images` run, not in the pull
    request.
  - The owner should set the Actions budget to $0 with "stop usage" on the organization, so a
    larger runner or a return to private cannot bill anything.

## D-0044 — The send library: `api` stores on partition owners over node links, admitted for the store of a send only; system frames signed and in a reserved format

- Date: 2026-11-14
- Status: accepted; built (report P02-send); **approved by the owner on 2026-11-14** ("Approve
  both": this decision and its two threat-model rows).
- Decided by: agent, under the owner's standing instruction (D-0041: "think like someone from
  Proton or a big corp"), then approved by the owner; D-0037 left the route from `api` to the
  partition owners to decide when the send crate was built.
- Context: D-0037 replaced the internal Send API with a `send` library linked by `delivery`,
  `api`, `calls` and `worker`, plus `PUT /v1/messages`. The mailbox is Iggy with one owner node per
  partition (D-0029, D-0034); a send must be stored by its partitions' owners. `api` is the
  internet-facing service most likely to be compromised.
- Options considered for how `api` reaches the owners:
  - **(A) Admit `api.` certificates to the delivery nodes' node links**, as a delivery node that
    does not own a partition reaches the owner today. Same wire, same code path, one hop. Risk:
    the node link serves every mailbox operation and key-store copies.
  - **(B) A send link on delivery nodes that accepts `api.` and runs the send path there.** It is
    the internal network Send API the owner removed in D-0037 (a second protocol, a second hop,
    a second path that can drift from the WebSocket's).
  - **(C) `api` owns partitions or writes Iggy itself.** Puts key stores and the master key on the
    internet-facing host, and a second writer per partition; refused outright.
  - **(D) Queue sends in Valkey for a delivery node to store.** Acknowledging before the mailbox
    holds the send breaks invariant 1 (the database is the only durable truth); refused.
- Decision: **(A), with authorization per kind of peer**, so `api` gets exactly what it needs:
  - **Node links admit by role.** `songbird_link::serve_admitting` takes one handler per
    certificate-name prefix (prefixes must end with a dot); a peer is served only by its own
    kind's handler. Delivery nodes keep every operation; peers listed in
    `[delivery.cluster] senders` (only `api.`, `calls.`, `worker.` may be listed; default none)
    get a **store-only handler**: `Store` is served, everything else (`Fetch`, `Ack`, `Count`,
    `Expire`, `Forget`, `Known`, `KeyStore`, and `PartDone`) is refused and counted
    (`IggyMailbox::sender_requests_refused`, runbook entry).
  - **`api` holds no mailbox.** `IggySender` (in `crates/mailbox`) implements only the store
    (`StoreSend`, a one-method trait every `Mailbox` also has): no Iggy client, no key store, no
    master key, no lease, no membership. It reads the partition leases (one `MGET` every third of
    a lease; the lease value names the owner) and points each partition at its owner. It splits a
    send with the owners' own routine (`store_on`, shared with `IggyMailbox`) and the delivery
    nodes' idempotency secret, so a retry over the other transport is a replay. It never sends
    `PartDone`: the home partition's re-driver completes a sender's multi-partition bookkeeping
    (about 2 s later), so a compromised `api` cannot mark another send's part stored early.
  - **Routing from `api`** uses `ValkeyRouter::publisher`: the delivery nodes' channel naming and
    sealing, no subscriber connections.
  - **One send path.** `crates/send` holds the device-list check, the reserved-prefix and
    duplicate checks, the idempotent store, routing, push on offline (`Pusher`, moved from
    `delivery`) and the device directory (moved from `delivery`, re-exported there). `delivery`
    calls `SendPath::store`, writes `SendResult`, then `SendPath::route`, then flushes once: the
    same order and the same allocations as before; `SendPath` is a set of borrows (no `Arc`
    clone per send: a reference count shared by every core would be a contended cache line).
  - **`PUT /v1/messages`.** Body: a WebSocket `Send` frame byte for byte, under the same
    `LimitsConfig`. Signed like every `api` request, and **authenticated from the headers before
    the body is read** (the signature covers the declared digest; `Content-Length` required and
    bounded first). Answer: `200` with the `SendResult` frame the WebSocket would send; HTTP errors
    only before the send path. Rate limit: the WebSocket's per-device numbers, counted across all
    `api` nodes in `valkey-hot` by a GCRA on Valkey's clock, under a keyed hash of the device
    (key from HKDF of the router's cluster secret); fails closed.
  - **System frames** (`crates/proto::system`, signer in `crates/send::system`): server notices
    travel as mailbox envelopes (durable, ordered, pushed) in a reserved format: an 8-byte magic,
    the recipient device, issue time, random notice ID (the send's idempotency key), kind, a body
    of at most 1 KiB, and an Ed25519 signature by the system key over a domain-separated
    transcript. The send path refuses user envelopes that begin with the magic (new reject reason
    9, `ReservedEnvelope`), so system frames are never user messages in either direction. `proto`
    stays free of cryptography (clients verify with their own aws-lc-rs); the system key is not
    deployed until a service issues notices (Prompt 3: "device list changed").
- Evidence (Apple M5 Pro, 18 cores, 48 GiB, macOS 27.2.1; compose images as pinned, under podman;
  report P02-send):
  - Allocation gate unchanged: 5.20 allocations (798 bytes) per message, before and after
    (`server_allocations_per_message_stay_within_budget`, budget 5.5).
  - Live tests on Iggy, SurrealDB, Valkey and RustFS on this Mac: 217 of 218 in the compose job's
    first command (the exception, `inv7_bounded_and_validated_input`, failed identically on
    `main` on macOS; the test is now robust to how macOS reports a refused write),
    `songbird-api` 8, `songbird-jobs` 12, `songbird-push` 7; `cargo xtask ci fast` passes.
  - New tests: `a_send_only_node_stores_on_the_owners_and_may_do_nothing_else` (Iggy cluster),
    `each_admitted_kind_of_peer_gets_only_its_own_handler`, five `send_api` end-to-end tests on
    Iggy (auth, limits and rate, idempotency across transports, offline push, system frames),
    send-path and system-frame unit tests with a fixed byte vector.
  - `bench/m7/suite.sh` on the VMPal VM `songbird-m7` (arm64, 12 vCPUs, kernel 7.0), `main`
    against this branch in one session, `IGGY_TMPFS=1`, checker PASS everywhere: steady p99
    2,339 against 2,124 µs, CPU per 10k messages 3.370 against 3.369 s, group p99 9,517 against
    9,991 µs, storm recovery 16.4 against 15.4 s; at 80,000/s (five runs each) p99 means 2,916
    against 3,056 µs, ranges overlapping (Mann–Whitney U = 8, not significant), server CPU per
    10k deliveries 0.427 s on both. No measurable cost from the extraction.
- Consequences: `api` can send with no new protocol and no extra hop, and can neither read nor
  delete anyone's messages; a compromised `api` can still store envelopes into mailboxes (as a
  compromised delivery node can: ciphertext recipients drop; threat model §6). `calls` and
  `worker` link the same crate and are admitted the same way when they send. Two threat-model
  rows, approved by the owner on 2026-11-14. A device using both transports has two rate budgets (at most
  twice the per-device rate).

## D-0043 — Milestone 7: the beta's load profile, how the targets are measured, where

- Date: 2026-11-13
- Status: accepted; results in report P02-M7. The owner approved the M7 gate on 2026-11-13,
  accepting this profile and the soak's move to the beta server.
- Decided by: agent, under the owner's delegation (D-0041: "think like someone from Proton or a
  big corp"); the master prompt leaves the targets to "validate and adjust with the owner"
- Context: M7's gate is "targets met, or gaps documented and accepted by the owner". The prompt
  states targets "at the beta's peak load" without defining that load, and the reference
  hardware (the beta server, a Hetzner `ccx33`: 8 dedicated vCPUs, 32 GB) does not exist yet.
- Decision:
  - **The beta's peak, defined.** 20,000 accounts at about 1.5 devices each: **30,000
    connections**, every one online at once (the worst case, not the average). **1,000 sends a
    second** 1:1 (about 4 messages a second for every 100 online people, several times a
    messaging app's evening peak) and **20 group sends a second** to 256-member groups (5,100
    deliveries a second). All with TLS 1.3 and the production session limits.
  - **What each target means, and how it is measured:**
    - *Server-side p99 send-to-deliver under 2 ms* is measured where it arises: from a `Send`
      frame read to the send durably stored, group commit included
      (`songbird_delivery_store_seconds`, a lock-free per-core histogram). Routing and the
      socket write add tens of microseconds. The load generator's client-observed latency is
      reported beside it as an upper bound.
    - *Recovery from a reconnect storm of every beta connection within 60 s, zero loss*:
      `loadgen --scenario storm` drops all 30,000 connections at once under peak traffic and
      times until the last device is connected again; the checker must pass.
    - *No allocation per message*: the M3 gate test stays (routing, writes and ACKs allocate
      nothing; the send path's five allocations are budgeted at 5.5).
    - *Cross-node p99 under 5 ms*: measured in M4 (cluster mode); not repeated unless the code
      on that path changes.
  - **Where:** a Linux VM on the owner's Mac (VMPal; Apple Silicon, arm64, 12 vCPUs, 32 GB,
    Ubuntu 26.04, kernel 7.0) runs the whole suite (`bench/m7/suite.sh`). It is not the
    reference hardware: an arm64 VM and a laptop. Its virtual disk takes about 9 ms per fsync
    (macOS flushes to its SSD on every one), so durable latency on it says nothing about a
    server's NVMe. The suite therefore runs Iggy's data in memory (`IGGY_TMPFS=1`) to measure
    the software path, as P02-M3 did, and the durable figure is a go-live check on the `ccx33`
    with the same command.
  - **Baselines:** each host class keeps its own baseline file; the suite fails when a tracked
    figure is more than 10 % worse. CI keeps the deterministic gates (allocations per message,
    the checker in every live test); timing gates need a quiet, fixed machine, so they run where
    the suite runs, not on shared CI runners.
- Results (report P02-M7):
  - **io_uring against epoll, measured again** (kernel 7.0, arm64, `bench/runtime-echo`): epoll
    9% faster on 1 core and 16% on 4, with lower p99. **epoll stays** (D-0028); io_uring adds
    kernel attack surface for a gain that is, at best, a few percent on other machines.
  - **mimalloc against glibc:** equal at light load, mimalloc's p99 27% lower at 80,000/s.
    **mimalloc stays.**
  - **ACK checkpoints** no longer take an Iggy write of their own under traffic; the beta's p99
    store latency dropped from ≤3 ms to ≤2 ms.
  - The 24-hour soak did not run (the owner's Mac cannot stay up a day). **The owner accepted the
    gap: the soak (`bench/m7/soak.sh`) runs on the beta server before launch**, a go-live check
    beside the durable-latency run of `bench/m7/suite.sh`.
- Consequences: the targets can be checked against definitions that are written down; the
  reference-hardware run (durable storage, x86) remains a go-live step.

## D-0042 — Hetzner only: off-site backups and OpenTofu state at Hetzner Object Storage

- Date: 2026-11-13
- Status: accepted (supersedes the provider choice in D-0040 and D-0041)
- Decided by: owner ("we dont use scaleway. only hetzner for now"); the agent designed the
  Hetzner setup
- Context: D-0040 and D-0041 put the off-site backups, and D-0009 the OpenTofu state of Hetzner
  environments, at Scaleway. The owner uses Hetzner only.
- Evidence (Hetzner's documentation, read 2026-11-13: Object Storage FAQ "Buckets & objects" and
  "S3 credentials"):
  - Object Lock with retention in **compliance mode**, set at bucket creation; versioning;
    lifecycle policies; console "Protection" against bucket deletion.
  - A key reaches every bucket **of its own project**; across projects, a bucket policy grants
    individual keys specific actions (`arn:aws:iam:::user/p<project>:<access key>`; `NotAction`
    is not supported). Keys are created in the console only.
  - Bucket settings take up to 15 minutes to apply everywhere.
- Decision:
  - **Backups:** Hetzner Object Storage in **Helsinki** (`hel1`), another location than the
    servers, so a site loss cannot take both.
    - Project `songbird-<env>-backups`: the bucket, and one key, the owner's admin key.
    - Project `songbird-<env>-backup-keys`: the writer, journal and verifier keys, and nothing
      else. The bucket policy grants writer and journal only `PutObject`/`PutObjectRetention`
      under `registry/` and `deletions/`, the verifier only reads and lists. So the data host and
      the worker still cannot read, list, delete or reconfigure, as in D-0040 and D-0041.
    - Compliance-mode Object Lock, versioned, expiry per prefix one day after its lock, console
      Protection on.
    - `deploy/bin/backups-up <env> apply` configures it (owner-run, AWS CLI against Hetzner's S3
      API; Hetzner Object Storage has no OpenTofu resources), and `check` proves with each key
      that Hetzner enforces every limit, the admin key unable to delete a locked version
      included, before the bucket is used. `deploy/bin/backups-policy selftest` runs in
      `validate-iac`. The Scaleway OpenTofu root is removed.
  - **OpenTofu state** of every environment: Hetzner Object Storage in Helsinki, in a project
    that holds only state.
  - **Code defaults:** `hel1.your-objectstorage.com:443`, region `hel1` (Ansible, `songbird-admin`,
    the worker's journal).
  - The Scaleway environment code (D-0009) stays, dormant, for a second provider later.
- Consequences: backups, state and servers share one provider and account. Different projects,
  keys and locations cover a compromised server, a lost location and operator error; they do not
  cover losing the Hetzner account itself (suspension, a legal order against Hetzner). Accepted by
  the owner for now. Cheap cover, optional: the owner downloads the newest monthly backup with the
  verifier key to an encrypted offline disk once a month (runbook step 10). Revisit when a second
  provider is added.

## D-0041 — Owner delegation of the M6 decisions; the deletion journal

- Date: 2026-11-13
- Status: accepted
- Decided by: agent, under the owner's explicit delegation ("i let you chose. think like someone
  from proton or a big corp"); the owner stated they have only a Hetzner VPS
- Context: report P02-M6 left five decisions to the owner: the gate, D-0040's four choices, the
  threat-model row for backups, a deletion journal, and what going live needs.
- Decisions:
  1. **M6 gate: approved under delegation, effective when PR #38's CI is green** (the bar the
     owner applied to M5). Met on 2026-11-13: 13 of 13 checks passed; merged as `d7894b5`. An author approving their own gate is weak separation of duties; the
     green CI on Linux, with the Iggy path and the new live tests, is the independent check.
  2. **D-0040's choices confirmed:**
     - RPO 5 minutes and RTO 2 hours for the registry.
     - **Superseded by D-0042 (owner: Hetzner only).** ~~Off-site at a different company from
       production.~~ Production is at Hetzner, so the backups go to Scaleway (EU, Object Lock in compliance mode, cents a month at this size).
       Backups at the production provider fail exactly when they are needed: account suspension,
       a legal order against the provider, a provider-wide incident. Hetzner Object Storage was
       not chosen even as a stopgap: nothing is deployed yet, so there is no gap to fill, and a
       stopgap tends to stay. If production ever moves to Scaleway, the backups move to the
       other provider (to build then).
     - The mailbox is never backed up.
     - The owner's identity is offline. A hardware key is not required: one paper copy in a
       safe, and one passphrase-encrypted copy (`age -p`) on a USB stick at a second place, the
       passphrase in the owner's password manager.
  3. **The threat-model row (deleted accounts in encrypted backups up to 93 days) is approved.**
     The master prompt's retention (7 daily, 4 weekly, 3 monthly) needs it; what makes it
     acceptable is that a restore can no longer bring a deleted account back (4).
  4. **The deletion journal is built.** Erasure (GDPR Art. 17, and the product's promise) must
     survive a restore.
     - Before deleting anything, the worker puts an empty tombstone in the backup bucket:
       `deletions/<time>-<HMAC-SHA256(journal key, account ID)>`, locked in compliance mode for 93
       days (as long as the oldest backup that can hold the account), expired the day after.
     - The worker's credential can only put under `deletions/` (bucket policy); it is required
       in staging and production (configuration validation), so no deployed worker deletes
       without a tombstone.
     - `songbird-admin backup restore` reads the journal key **before** restoring (no key: it
       refuses, unless `--no-journal`, which is audit-logged), then, after the import, starts the
       deletion again, through the outbox, of every restored account with a tombstone. The
       worker then clears every store again. Account IDs are random and never reused, so a
       tombstone's age does not matter; only `--before` (after a compromise) limits which count.
     - A tombstone holds no account ID: without the journal key a reader of the bucket learns
       only that some account was deleted at some time. That is a new §1 row, approved here.
  5. **Going live** needs, from the owner (provider per D-0042): the Hetzner backup projects
     and keys, the owner's age public key, and a second small Hetzner server for the
     verification environment (about EUR 4 a month). Nothing is deployed yet, so nothing is
     needed now.
- Evidence: `a_deletion_after_the_backup_survives_the_restore` (RustFS, SurrealDB, age: the
  account deleted after the backup comes back disabled with its deletion queued, the others
  untouched; a restore without the key refuses before touching anything);
  `account_deletion_is_verified_across_every_store` now also checks the tombstone and that it
  holds no identifier; the backups root's `tofu test` (journal writer limited to
  `deletions/*`).
- Consequences: the worker needs the journal's put-only key and the journal key; restores need
  the journal key (environment SOPS). A restore after a compromise uses `--before` for the
  journal too: tombstones written by an attacker holding the worker's key could otherwise
  delete accounts. Deployment templates for the services' own sections (the worker's included)
  are still to write; until then the validation refuses a deployed worker without the journal.

## D-0040 — Milestone 6: backups that hold no messages, age-encrypted off-site copies, store generation with client resend

- Date: 2026-11-13
- Status: accepted; built and measured in M6 (report P02-M6); the four choices below confirmed
  under the owner's delegation (D-0041)
- Decided by: agent under the owner's standing instruction ("think like a Proton founder")
- Context: master prompt §6 and milestone M6. What holds state that cannot be rebuilt changed
  since the prompt was written: the mailbox is Apache Iggy (D-0029) with per-message keys that are
  never backed up (D-0031); SurrealDB holds the account registry (D-0036); RustFS holds
  attachments (30 days at most) and, from Prompt 10, users' backup vaults.
- SurrealDB 4's recommended method (read 2026-11-13 in SurrealDB's "Backups & recovery" and
  `surreal db export` documentation): logical export (`surreal db export`, restored with
  `surreal db import`), optionally with volume snapshots; no point-in-time recovery or incremental
  backups (each export is one moment); copying SurrealKV files is safe only with the datastore
  closed; a dump holds no access signing keys and no record history (Songbird uses neither).
- Owner choices (recommendations, awaiting confirmation):
  1. Targets as proposed in §6: registry RPO ≤ 5 min, RTO ≤ 2 h; vaults RPO ≤ 24 h.
  2. Off-site, write-once copies at Scaleway Object Storage (Object Lock, EU), confirming D-0009.
     **Superseded by D-0042: Hetzner Object Storage, another project and location.**
  3. **The mailbox is never backed up.** Its envelopes could not be opened anyway (D-0031: keys
     never backed up); after a restore clients resend what has no delivery receipt (store
     generation). No message ciphertext outlives its delivery or 30 days in a backup.
  4. The age identity that can decrypt backups is held offline by the owner, in two places
     (a hardware key and a paper copy); never on a server.
- Decision (design):
  - **What is backed up:** the SurrealDB registry, by `surreal db export` every 5 minutes, through
    `songbird-admin backup`. Not backed up: the mailbox (above), Valkey (rebuilds itself; the
    outbox re-creates critical jobs), attachments (transient ciphertext; a resend after a restore
    re-uploads), secrets (SOPS in the repository already). Vaults join when Prompt 10 builds them.
  - **Encryption:** with the reference `age` tool (pinned, checksum-verified), to two recipients:
    the owner's offline identity and the restore-verification identity (below). No custom crypto.
  - **Off-site and immutable:** uploaded with S3 Object Lock in compliance mode, retention set
    per object (5-minute exports 24 h; the first export of each day 7 days, of each week 4 weeks,
    of each month 3 months), expiry by the bucket's lifecycle rule. The production credential can
    only put objects: it can neither read, list nor delete them, so a compromised server can
    neither read old backups (which hold deleted accounts until retention ends) nor destroy them.
  - **Daily restore verification:** not on production (a decryption key there would let an
    attacker recover deleted accounts from backups). This departs from the master prompt's
    "daily `worker` job" on purpose: the `worker` runs on production hosts. A separate verification job with its own
    read-only credential and its own age identity restores the latest export into a scratch
    SurrealDB, runs consistency checks (counts, references between devices and accounts, a sample
    of reads), and alerts when the latest verified backup is older than 24 hours. Its identity is
    rotated by re-encrypting nothing: new exports use the new recipient; old ones age out.
  - **Store generation:** stored in SurrealDB (`store:g`), read by delivery at startup
    and followed like the directory; every restore, and every loss of the mailbox, increments it
    (`songbird-admin generation bump`, part of the restore runbook). Clients that see it grow
    reset their cursor (built in M1) and resend every message without a delivery receipt from the
    last 30 days, reusing each message's idempotency key (a mailbox that survived replays it; a
    lost one stores it again); recipients drop repeats by the message ID inside the envelope.
  - **Drills:** `bench/m6/restore-drill.sh` times a full restore on the compose stack under load:
    back up, destroy SurrealDB and Iggy data, restore, bump the generation, let clients resend;
    the delivery checker must pass. The gate's timed drill runs it.
- Implementation (M6):
  - `songbird-admin backup run|verify|restore`, `generation show|bump`, `accounts import`;
    restore, bump and import need `--confirm <namespace>/<database>` and write an append-only
    audit log; restore only into an empty database.
  - **Restores trust the server's records, not the uploader's:** the writer key can put, and a
    put to an existing name makes a new current version on a versioned bucket, while the age
    recipients are public. So a compromised data host could replace an older backup with one
    of its own. Restores read the first stored version of each name, chosen by the server's
    `LastModified`; a name written twice, or a backup named for another time than it was
    stored at, fails verification and is never restored; `--before` restores from before a
    compromise.
  - The backup timer exports as a SurrealDB database user with the `VIEWER` role.
  - Off-site: `deploy/tofu/envs/backups`, an owner-only root (its own state and an
    Organization-level key, not the deploy pipeline's): a dedicated Scaleway project, a
    versioned bucket with compliance-mode Object Lock, expiry per tier one day after its lock, a
    writer limited to `PutObject`/`PutObjectRetention` and a verifier limited to reading.
  - Verification runs on a host in an environment of its own (topology role `verify`, which the
    topology module refuses beside production roles), set up by the owner with
    `backup-verify.yml`; its identity and read key are in an owner-only SOPS file.
  - The client keeps a bounded send log (100,000 messages, 30 days) and remembers receipts that
    arrive before its own `SendResult`, so a confirmed message is never resent.
- Evidence: report P02-M6; `bench/m6/restore-drill.sh` (3,000 devices at 5,000/s: outage 1.23 s,
  checker PASS; without resend 11,581 lost); `an_overwritten_backup_is_never_restored_and_verify_reports_it`;
  the tofu test of the backups root.
- Consequences: backups contain account and device metadata only (encrypted, write-once,
  unreadable from production); recovery of undelivered messages depends on clients (Prompt 4's
  delivery receipts make it complete; until then the Rust client keeps its own send log). Needs
  from the owner: confirmation of the four choices, a Scaleway project with Object Storage, and
  the age identity's public key.

## D-0039 — CI on a self-hosted runner, isolated, with Forgejo to follow

- Date: 2026-11-13
- Status: superseded by D-0045 (the repository became public: GitHub-hosted runners cost nothing,
  and a self-hosted runner must never run code from outside pull requests); the scripts stay for a
  private forge later
- Decided by: owner (GitHub Actions minutes exhausted; "do both, runner first": a self-hosted
  runner now, a move to self-hosted Forgejo next); setup by agent.
- Context: the private repository's 2,000 free monthly minutes ran out during M5. The nightly
  workflow and six image builds per push were the largest consumers.
- Decision:
  - **Runners** on the owner's Hetzner VPS (`coolify.sockudo.io`, Falkenstein; 8 x86 cores,
    16 GB, Ubuntu 24.04), which also runs Coolify and the Sockudo docs. Two runners
    (`songbird-1` with the `songbird-stack` label for jobs that start the compose stack or bind
    fixed ports, one at a time; `songbird-2`), as systemd services.
  - **Isolation:** an unprivileged `ci` user with its own **rootless Docker** daemon: CI jobs
    cannot see or reach the host's Docker (verified: `permission denied` on the host socket, zero
    containers visible). Caps through systemd slices: runners 6 cores and 7 GB, the rootless
    daemon and its containers 4 cores and 5 GB. Runner units with `NoNewPrivileges`,
    `ProtectSystem=full`, private `/tmp`. No Songbird production secrets on the host.
  - **Not ephemeral:** an ephemeral runner re-registers for every job, which needs a long-lived
    GitHub token on the host; persistent runners on a private repository that only the owner
    pushes to keep less on the box. Registration tokens (one hour) are fetched with `gh` and
    passed over SSH, never stored.
  - **Rootless details:** AppArmor profile for `rootlesskit` (Ubuntu 24.04 restricts unprivileged
    user namespaces); containers reach the host's loopback through `10.0.2.2`, used by
    `cargo xtask autobahn` when `SONGBIRD_AUTOBAHN_HOST` is set; rustup 1.29.3 from upstream,
    checksum-verified (Ubuntu's 1.26 cannot install the toolchain `rust-toolchain.toml` names
    without arguments).
  - **Workflows:** `ci`, `codeql` and `nightly` run on the runners; `release` and `deploy` stay on
    GitHub-hosted runners (rare; they sign and attest releases). Docs-only pull requests skip
    `ci` and `codeql`.
  - Reproducible: `deploy/ci-runner/provision.sh` and `add-runner.sh` (idempotent).
  - Runner units use `KillMode=mixed`, not GitHub's suggested `process`: with a private `/tmp`, a
    listener that outlived a restart kept taking jobs in a namespace whose `/tmp` was gone (the
    first CI run's CodeQL and Ansible jobs failed on it).
- Consequences: no minute limits; CI depends on one VPS (a dead VPS means local checks until it is
  rebuilt from the scripts). The host's other workloads share the kernel. Next: Forgejo
  (self-hosted forge and Forgejo Actions), with GitHub kept as a private mirror; that move is
  recorded when made.

## D-0038 — Prompt 3 amendment: invite-only registration

- Date: 2026-11-13
- Status: accepted (prompt amended; built in Prompt 3)
- Decided by: owner (prompt amendment)
- Context: the launch is invite-only. Registration abuse controls in Prompt 3 (proof of work,
  per-IP throttles) do not limit who joins, and an invite system is the usual place where a
  messenger quietly records its social graph.
- Decision: `docs/prompts/03-identity.md` gains an **Invite-only launch** item under "Also build":
  - a server-side invite-only mode, switchable off without a migration;
  - random invite codes stored only as hashes, single- or multi-use, with expiry, and
    rate-limited checks so codes cannot be guessed;
  - a per-user invite allowance (configurable, for example five) and admin-generated batches;
  - **who invited whom is not stored by default**: only per-user counts. Storing the link for
    abuse handling would need the owner's decision here and a threat-model row.
  - Tests: valid, expired, reused and guessed codes; quota limits; mode switched off.
- Consequences: Prompt 3 has not started, so nothing is built yet; its issue gains the item in
  Build and its tests in Gate. Open owner decision: whether to store inviter links for abuse
  handling (default no).

## D-0037 — Prompt 2 amendment: no internal network Send API; a `send` library and `PUT /v1/messages`

- Date: 2026-11-13
- Status: accepted (prompt amended); built (D-0044, report P02-send)
- Decided by: owner (prompt amendment)
- Context: Prompt 2 asked for an internal, mutual-TLS "Send API" so `api`, `calls` and `worker`
  could send through the store-then-route path. A network hop adds latency, a second protocol to
  secure, and a second path that can drift from the WebSocket's.
- Decision: `docs/prompts/02-realtime.md` replaces that item:
  - the **`send` crate** (validate, store, publish on the device's Valkey channel) is a library
    that `delivery`, `api`, `calls` and `worker` link directly, so every send takes the same
    tested path with no extra hop;
  - server-originated notices (for example "your device list changed") are server-signed
    system frames, never user messages;
  - for clients with no open WebSocket (notification quick-reply, share extension, failed
    socket), `api` exposes **`PUT /v1/messages`**, which takes the same encrypted envelopes as
    the WebSocket `Send` frame and calls the same crate.
  - The amended text says "store in SurrealDB"; the store is the mailbox, which is Apache Iggy
    since D-0029 (SurrealDB holds the registry), so the crate stores through the `Mailbox` trait.
- Evidence: no internal Send API exists in the code (searched 2026-11-13), so there is nothing
  to refactor. The worker's device link (D-0036, `[delivery.internal]`) is not a send interface:
  it accepts only `worker.` certificates and only Forget and Known.
- Consequences: still to build in Prompt 2, before its final gate:
  - extract the send path from `services/delivery/src/session.rs` (device-list check,
    idempotency, store, route, push on offline) into `crates/send`;
  - `api`'s `PUT /v1/messages` on it, signed like every `api` request, with the same limits as the
    `Send` frame; server-signed system frames in `crates/proto`;
  - `api`, `calls` and `worker` then need the mailbox and router connections `delivery` has.
    With Iggy partitions owned by delivery nodes (D-0034), a send from `api` reaches a
    partition's owner over node links like a non-owning delivery node does, which needs `api`
    nodes admitted to those links (today `delivery.` certificates only); to decide when built.

## D-0036 — Milestone 5: sealed jobs, push that leaks nothing, a minimal account registry, uploads through `api`, deletion proven across every store

- Date: 2026-11-12
- Status: accepted (design); built and measured in M5
- Decided by: owner for scope (a minimal account and device registry in SurrealDB now; push
  tokens and attachment records added to the threat model's list); design by agent under the
  owner's standing instruction ("think like a Proton founder or a top-tier engineer").
- Context: M5 builds `jobs` with an outbox, `push`, `worker` and `api` with RustFS uploads. Gate:
  an offline device receives a push end to end; account deletion verified across every store.
  No account store existed (delivery read a static file); the mailbox is Iggy (D-0029), owned
  per partition by delivery nodes (D-0034); RustFS listens on loopback behind an mTLS tunnel
  (D-0035), so clients can never reach it directly.
- Decision:
  - **Account registry (`crates/accounts`, SurrealDB).** Tables `account` and `device` (IDs,
    the Ed25519 auth key, a `disabled` flag), `directory:version` bumped by every change. Delivery
    loads its directory from SurrealDB and reloads it when the version changes (polled every
    second; the static file stays for development). Registration proper (usernames, keys, proof
    of work) is Prompt 3; until then accounts are created through an internal mutual-TLS endpoint
    of `api`.
  - **Jobs (`crates/jobs`, Valkey Streams on `valkey-jobs`).** One stream per kind (`push`,
    `cleanup`, `deletion`; `backup` arrives with M6), one consumer group each. Jobs carry IDs
    only, and **every job is sealed** (AES-256-GCM-SIV under a key derived from the jobs secret,
    bound to the stream and the job ID): `valkey-jobs` persists to disk, and a plaintext queue of
    device IDs would be a record of who was messaged when. Per-job `XACK` plus `XDEL` (an
    acknowledged job leaves memory and the AOF rewrite). Stuck jobs: `XPENDING … IDLE` then
    `XCLAIM` (instead of `XAUTOCLAIM`, because `XPENDING` also returns the delivery count, which
    bounds retries of a job that crashes its consumer). Failures: exponential backoff with full
    jitter through a delayed sorted set promoted by a Lua script; after the last attempt a
    dead-letter stream (capped) with a metric to alert on. Every handler is idempotent.
  - **Outbox.** A SurrealDB `outbox` table written in the same transaction as the change that
    needs a job (account deletion); a relay in `api` and `worker` moves rows to the stream and
    deletes them. A crash between the two repeats a job, which handlers tolerate.
  - **Delivery → push.** `Routed::Offline` enqueues a push job without touching the hot path:
    a per-core debounce (one job per device per window) and a bounded buffer flushed as one
    pipelined `XADD` batch; when Valkey is down the buffer drops and counts (the message is safe
    in the mailbox; the device fetches it at its next connection; runbook).
  - **Push tokens.** Registered through `api`, **sealed to the push service's X25519 public key**
    (ephemeral X25519, HKDF-SHA256, AES-256-GCM; `api` and `worker` hold only the public key, so
    only `push` can ever read a token), stored under a keyed hash of the device ID (HMAC-SHA256,
    push-index secret) so the table alone does not link a token to a device. Deleted at once when
    the provider reports the token unregistered, and with the device.
  - **Push service.** APNs (HTTP/2, ES256 provider token, `mutable-content: 1`, one generic alert
    text, constant `apns-collapse-id`), FCM HTTP v1 (OAuth 2 service-account token, high-priority
    data message with no data, constant `collapse_key`), UnifiedPush (Web Push, RFC 8291
    `aes128gcm` and RFC 8292 VAPID, constant body). Every push looks identical whatever caused
    it. Per-device debounce, a circuit breaker per provider, retries through the job queue.
    Provider credentials exist only in this service's configuration. All crypto through
    aws-lc-rs; HTTP/2 through `hyper`'s client connection API (adds `h2`).
  - **API without a framework.** `hyper` server directly (already in the tree), not Axum: a
    handful of endpoints, bodies bounded before reading, fewer crates to audit. Device requests
    are signed with the device's Ed25519 key over a domain-separated transcript (method, path,
    server name, timestamp, nonce, body digest); timestamps within 60 s and nonces single-use
    (keyed hash in `valkey-hot`, expiring). Account creation and test hooks are on a separate
    mutual-TLS listener.
  - **Attachments.** Uploads stream through `api` to RustFS (RustFS is never exposed): a grant
    fixes an exact padded size and how many recipient fetches are due; the upload must match the
    size exactly; object names are 32 random bytes (no identifiers). After upload the record holds
    no link to the uploader. Each download decrements the count; at zero a cleanup job deletes
    the object, and the worker deletes everything older than 30 days. Our own S3 client (SigV4
    with aws-lc-rs over `hyper`), instead of the AWS SDK and its dependency tree. Each service
    gets its own least-privilege RustFS credential (D-0035).
  - **Account deletion.** `api` disables the account's devices (sessions refused within a
    directory reload) and writes the outbox row in one transaction. The worker then, each step
    idempotent: asks delivery, over a mutual-TLS internal link that accepts only `worker.`
    certificates and only these operations, to close the devices' sessions and **forget** their
    mailboxes (pending entries acknowledged, so their keys are punctured, and counters dropped);
    deletes push tokens, pending upload
    grants and their partial objects, device and account rows; repeats the mailbox step after
    the directory has propagated; and verifies every store holds nothing (SurrealDB rows, mailbox
    state on the owner, push tokens, RustFS objects of pending grants). Attachments already sent
    are not linked to the account by design; they go when fetched or after 30 days. Backups are
    M6's.
- Implementation (refinements while building):
  - **No tombstones.** The design had a short tombstone so a send racing the deletion would skip
    the device; built instead: the worker forgets the mailboxes again once every node has
    reloaded its directory (`propagation_ms`, default 3 s), then verifies. Simpler (no new
    state in the writer, nothing that expires) and the verification proves the result.
  - **Mailbox `Forget` record** (sealed format 4; format 3 still read): acknowledges the
    devices' pending entries (keys punctured) and drops their counters; replay applies it, so a
    restart or a standby's takeover keeps nothing. Routed to the partition owner over node
    links (`Forget`, `Known`). `Mailbox::forget` and `Mailbox::knows` on every backend.
  - **Directory** swapped whole with `arc-swap` 1.9.5 (constitution: hot-reloaded state;
    readers take no lock; one new crate plus `rustversion`, a proc-macro). `arc-swap` is exempted
    in `cargo vet` pending an audit (its publisher is not trusted by two imported sets, D-0016),
    like the other client libraries; `h2`'s publisher record is in `supply-chain/imports.lock`.
    `Router::close_everywhere` closes a deleted device's session on every node.
  - **API**: `hyper` 1.12.0 directly; the `api` crate is a library so tests run it in process;
    a signed client (`songbird_api::client`) for tests and tools. A download counts its fetch
    when its last byte is handed to hyper (hyper stops polling a body at `Content-Length`, so
    end-of-stream never comes; found by the live test).
  - **Push service** (`services/push`, built on `crates/push-providers`): debounce keyed by the
    push-row hash (no device IDs in memory), first attempts only; an unregistered token's row
    is deleted only if it still holds the token that failed (a re-registration in between is
    kept); a VoIP token reported unregistered deletes the whole APNs row (the app re-registers).
  - `crates/valkey` holds the self-healing connection (moved from the router) and shared
    settings; `crates/accounts` the registry and push-token sealing; `crates/link::devices` the
    worker's request format.
- Evidence (Apple M5 Pro, 18 cores, 48 GiB, macOS 27.2.1; Docker 6.1.4 Linux VM; compose images
  as pinned; release build; loopback; [P02-M5 report](reports/P02-M5.md)):
  - Gate: `tests/e2e/tests/gate_m5.rs` `an_offline_device_receives_a_push_end_to_end` and
    `account_deletion_is_verified_across_every_store` pass (3 of 3 runs) on SurrealDB (registry
    and mailbox), valkey-hot, valkey-jobs and RustFS. Iggy cannot run on this machine (the Docker
    VM's kernel refuses io_uring even unconfined); the Iggy forget test
    (`forgotten_devices_leave_nothing_readable_and_no_counters`) and the gate on Iggy run in the
    Linux compose CI job.
  - Job queue: 74,800 enqueues/s (pipelined batches of 256), 166,600 consumed, acknowledged and
    deleted per second (`m5_numbers`).
  - Attachments through `api` to RustFS: 1 MiB upload p50 11.1 ms / p99 12.1 ms (90 MiB/s),
    download p50 3.2 ms / p99 3.7 ms; 16 MiB upload p50 114 ms / p99 120 ms (141 MiB/s),
    download p50 13.4 ms / p99 14.4 ms (1.2 GiB/s).
  - Live tests: `crates/jobs` (5), `crates/accounts` (3), `crates/s3` (5), `services/api` (3),
    `services/push` (1 covering bursts, calls, unregistered, retry, no identifiers); unit tests
    for sealing, signing, record and wire formats (Forget, Known), push-token sealing and every
    provider (RFC 8291 vector, SigV4 vectors).
- Consequences: Valkey still learns nothing (routing D-0034; jobs sealed); new metadata limited
  to the two rows the owner approved; the static directory is no longer the only source of
  devices, so `delivery` becomes deployable once Prompt 3 adds registration.
- Dependencies (s3): `crates/s3` (`songbird-s3`) adds no crate to `Cargo.lock`. It enables
  hyper 1.12.0's `client` feature in its own manifest (the workspace keeps `http1` and `server`);
  that feature's dependencies `want`, `pin-project-lite` and `smallvec` were already locked.
  Everything else (aws-lc-rs for HMAC-SHA256 and SHA-256, hyper-util 0.1.21's `TokioIo`,
  tokio-rustls, rustls, bytes, futures-core, hex, zeroize, thiserror) was already a workspace
  dependency. APIs read in the pinned sources first: hyper `client::conn::http1::{Builder,
  SendRequest::{ready, try_send_request, is_closed}}`, `TrySendError::take_message` and the h1
  dispatcher's body loop (it stops polling a body at `Content-Length`, so the upload body holds
  the completing chunk back until the source confirms its end); http-body 1.1.0 `Body`,
  `Frame`, `SizeHint`; aws-lc-rs 1.19.0 `hmac::{Key, sign, HMAC_SHA256}`, `digest::digest`;
  tokio-rustls 0.26.6 `TlsConnector::connect`. SigV4 is checked against AWS's published vectors
  (`get-vanilla`, `get-vanilla-query-order-key-case`, `get-vanilla-empty-query-key`, and the S3
  GET object, PUT object, GET lifecycle and list examples); `crates/s3/tests/rustfs_live.rs` runs
  against RustFS 1.0.5 in the compose job.
- Dependencies (push providers, `crates/push-providers`): one crate new to `Cargo.lock`, **`h2`
  0.4.20**, brought by enabling `hyper`'s `client` and `http2` features (HTTP/2 to APNs and FCM
  through `hyper::client::conn::http2`; Apple requires HTTP/2). Published by Sean McArthur like
  `hyper`, so covered in `cargo vet` by a `trusted.h2` entry under D-0016's rule; MIT. Its own
  dependencies were all in the tree already. Direct dependencies already in the tree, now in
  `[workspace.dependencies]`: `serde_json` 1.0.154 (service-account file, OAuth and provider error
  bodies, JWT claims; off the hot path, response bodies capped at 16 KiB before parsing) and
  `webpki-roots` 1.0.12 (Mozilla's roots compiled in, so the push service does not depend on the
  container's CA bundle; CDLA-Permissive-2.0, exception already in `deny.toml`). Not taken:
  `jsonwebtoken`, `p256`, `ring`, `base64` (JWTs, VAPID and RFC 8291 use our own 60-line
  unpadded base64url, tested against RFC 4648), `url` (endpoints parsed with `http::Uri` plus
  explicit checks). All signing, ECDH, HKDF and AES-GCM through aws-lc-rs 1.19.0; APIs read in the
  pinned sources (hyper 1.12.0 `client::conn::{http1,http2}`, `server::conn::{http1,http2}`;
  hyper-util 0.1.21 `rt::{TokioExecutor, TokioIo, TokioTimer}`; aws-lc-rs `agreement::{PrivateKey,
  agree}`, `signature::{EcdsaKeyPair, RsaKeyPair}`, `hkdf`, `aead::LessSafeKey`; http-body-util
  0.1.5 `Limited`; rcgen 0.14.10 for the mocks' test CA, behind the `test-support` feature).

## D-0035 — Object storage: RustFS replaces Garage

- Date: 2026-11-12
- Status: accepted
- Decided by: owner ("replace garage with rustfs"); a change to the constitution's locked stack.
- Context: Garage v2.5.0 (D-0007) was the S3 store for encrypted attachments and backup vaults.
  No Songbird crate talks to S3 yet (attachment uploads arrive in P02-M5), so the change touches
  only docker compose, CI, Ansible, secrets generation and the documentation.
- Options considered: keep Garage v2.5.0; RustFS 1.0.5 (Apache-2.0, written in Rust). No benchmark
  between the two was run; the owner chose RustFS directly. Upload throughput and p99 are measured
  on RustFS in P02-M5.
- Evidence (read from the RustFS 1.0.5 source and its GitHub releases and advisories, 2026-11-12):
  - Releases: 1.0.0 GA on 2026-09-16; 1.0.5 on 2026-11-10 (five patch releases in eight weeks).
  - 43 published GitHub security advisories since December 2025, mostly authorization flaws (IAM,
    bucket policies, presigned uploads, service accounts). Eight affect 1.0.0 or 1.0.1 and are
    fixed in 1.0.2, three of them high: Object Lock COMPLIANCE bypassed by force-deleting a bucket;
    the FTP, SFTP and WebDAV listeners bypass bucket policies; SSE-C objects expose the plaintext
    MD5 as their ETag. None is published against 1.0.5.
  - Defaults that matter here: the web console is on (`RUSTFS_CONSOLE_ENABLE`, default true); an
    update check calls `https://version.rustfs.com/latest.json` (`RUSTFS_CHECK_UPDATE`, default
    true); FTP, FTPS, SFTP and WebDAV are off by default; the "Connect" heartbeat runs only when
    `RUSTFS_CONNECT_*` is configured. The admin API is served on the S3 port. Root credentials come
    from `RUSTFS_ACCESS_KEY` and `RUSTFS_SECRET_KEY` (access key at least 3 characters, secret at
    least 8); the image entrypoint warns on the default `rustfsadmin` pair. Health: `/health/ready`.
    The image runs as uid 10001. A single data path skips the distinct-disk check, so single node,
    single disk needs no unsafe override.
- Decision: RustFS 1.0.5, single node and single disk (like Garage with replication factor 1), in
  compose and on the data host:
  - only the S3 API listens: `127.0.0.1:9000` on the data host, reached from the private network
    through one ghostunnel mutual-TLS tunnel on port 9010 (Garage needed three ports: RPC 3901,
    S3 3910 and admin 3913);
  - console, FTP, FTPS, SFTP, WebDAV and the update check set off explicitly; logs to stdout;
  - container without capabilities, `no-new-privileges`, data in `/var/lib/songbird/rustfs`
    owned by uid 10001;
  - secrets `rustfs_access_key` and `rustfs_secret_key` (generated by `deploy/bin/secrets-init`
    and `cargo xtask dev-env`) replace Garage's RPC secret, admin token and metrics token. No
    layout step: `cargo xtask compose up` and the data role no longer apply one.
- Consequences:
  - Objects stay client-side ciphertext, so an authorization flaw in RustFS exposes ciphertext,
    sizes and object names, not content. Keep it that way: object names carry no identifiers.
  - Watch RustFS advisories and upgrade promptly; the image digest is still to be pinned (see Open
    owner decisions).
  - P02-M5: give each service its own least-privilege RustFS credential instead of the root pair;
    prefer uploads through `api` or presigned PUT with an exact length (presigned POST and
    presigned uploads have had three advisories); do not enable SSE-C (plaintext-MD5 ETag
    advisory) or Object Lock until their fixes have aged.
  - Multi-node later (vault RPO, three copies across zones) needs RustFS distributed mode or site
    replication and `RUSTFS_RPC_SECRET`; decided when Prompt 10 arrives.
  - Developers with an existing `.env` run `cargo xtask dev-env --force`.

## D-0034 — Milestone 4: Valkey routing that sees nothing, owned partitions over node links, replicated key stores

- Date: 2026-11-12
- Status: accepted (design); built and measured in M4
- Decided by: agent under the owner's delegation ("choose the best variant for maximum speed and
  security; think like someone from Proton"; the owner dropped the Valkey-against-Iggy routing
  comparison)
- Context: M4 runs several delivery nodes. The master prompt's cross-node design assumed a shared
  SurrealDB mailbox; with Iggy (D-0029) every partition has exactly one writer, and with D-0031
  its key store is on that writer's disk.
- Options considered for the key store across nodes: (A) local disk only: a dead node's partitions
  wait for it and are lost with its disk; (B) the key store in persistent, replicated Valkey: fast
  takeover, but sealed keys in a networked store and deleted keys in its append-only file until a
  rewrite; (C) the owner replicates its key store to a standby node over a mutual-TLS link: fast
  takeover, keys never leave our nodes.
- Decision:
  - **Routing: Valkey pub/sub** (master prompt default), one channel per device, the
    subscriptions being the presence registry (`PUBLISH` returns 0: offline; a new connection
    publishes `close` before subscribing). Valkey learns nothing: channel names are keyed hashes of
    the device ID (HMAC-SHA256, cluster secret), payloads (envelope notifications, close) are
    sealed with a cluster key (AES-256-GCM-SIV, bound to channel and kind; HKDF from the cluster
    secret in the secrets store, rotatable), connections use TLS
    with the internal CA (D-0012). Re-subscribe in batches after a Valkey restart or failover.
  - **Mailbox partitions: one owner node each**, a lease in Valkey (renewed; expiry hands the
    partition over), Iggy producer epochs fencing any stale owner (D-0029). Sends, fetches and
    ACKs for a partition owned elsewhere go to the owner over **node links**: per-core framed TCP
    with mutual TLS (internal CA), so envelopes never pass through a third-party store.
  - **Key stores: option C, three copies.** The owner copies every key-store write to two
    standby nodes over node links, the second in another zone (D-0034 revision, after the owner
    asked whether Proton or Signal would accept one standby: no; three copies across failure
    domains is the norm). A new key window seals records only once at least one standby holds
    it; punctures follow within the key interval, so an acknowledged message is unopenable on
    every copy within about a second. On the owner's death its first live standby takes the
    lease and the partitions.
- From Sockudo's Redis Cluster work (sockudo/sockudo#510 and its sharded pub/sub transport),
  adopted: subscriber connections are pinged and replaced when silent (half-open connections
  otherwise miss messages); no single hot channel (our per-device names are keyed hashes, so they
  spread evenly over hash slots; any future node-wide channel is bucketed across slots); changes of
  channel layout (rotating the cluster secret, moving from `PUBLISH` to sharded `SPUBLISH` when
  Valkey becomes a cluster) roll out in adjacent-compatible phases (publish both, subscribe both,
  drop the old), duplicates during the overlap being dropped by `seq`; for the cluster, a
  slot-aware subscriber with one connection per shard primary (`redis-rs` exposes no sharded
  subscribe on its cluster client); no replica connections (the router never reads).
- Implementation (refinements found while building and chaos-testing):
  - Every Valkey connection used for commands (publishes, leases, members) is a self-healing
    multiplexed connection that drops itself on an I/O error, timeout or refusal and reconnects
    on the next command: `redis-rs` multiplexed connections stayed dead after a Valkey restart
    (chaos run 2 hung, leases lapsed and two nodes ran one partition until Iggy fenced it).
  - Leases: `SET NX PX` and Lua renew/release keyed by the holder; default lease 3 s. Members
    in a sorted set whose expiry scores come from Valkey's clock (a Lua script reads `TIME`), so
    no node clock matters. Placement by rendezvous ranking (SHA-256 of member and partition):
    the first should own the partition; its standbys are the next one and the next one in a
    zone neither of them is in.
  - Takeover of a free partition: the old owner's first live standby that holds a copy at once,
    the next a lease period later, anyone else after three. One extra lease period only if the
    owner may be alive: still a member, or Valkey just lost everything (each node notices when
    its own registration vanished). No wait after a graceful handover (`released` marker). A
    node still running a partition whose lease vanished takes it back with `SET NX` without
    restarting anything; it stops only if another node holds the lease.
  - Rebalancing: an owner hands a partition to the node ranked first for it once that node has
    been a member for two lease periods and holds the whole store (it is then the first
    standby), one partition per round; the handover is the graceful one.
  - Key-store replication: the paged key store's write returns a replica (the changed pages);
    a standby validates page names and epochs before applying. A new standby, or one a copy
    failed to reach, first gets the whole store, which also deletes key files it no longer
    lists. A node that has not been a standby of a partition for three lease periods deletes its
    copy. A window becomes usable only when the replicator reports a standby holding everything
    (or no other node is live).
  - Node links: a stopped server closes its open connections (a stopped node acknowledges
    nothing); a client fails calls on a connection the peer closed at once.
  - Close messages older than 30 s are ignored (a replayed close cannot evict a session).
- Dependencies: `redis` 1.8.1 (default features off; Tokio and rustls only), bringing `arcstr`,
  `async-lock` and `xxhash-rust` (the last under BSL-1.0, an OSI-approved permissive licence:
  exception in `deny.toml`); all four exempted in `cargo vet` pending audits (same footing as the
  other client libraries).
- Evidence (AMD Ryzen 9 7950X, three delivery nodes of 2 cores, Iggy on tmpfs, Valkey 9.1.3
  container, twelve partitions; [P02-M4 report](reports/P02-M4.md)): cross-node p99 0.7 ms at
  5,000 messages/s, 1.0 ms at 20,000, 2.0 ms at 50,000 (two of three messages crossing nodes);
  chaos phases (partition owner `kill -9`, Valkey restart without persistence, owner SIGTERM,
  two nodes killed at once, rolling restart) pass the checker with no loss, duplicate or
  reordering; failover about 3 s after a crash at a 3 s lease, 4.6 s with two nodes killed.
  Tests: `crates/router/tests/valkey_live.rs` (6, including dropping every Valkey connection
  mid-run), `crates/link/tests/link.rs` (4), `crates/mailbox/tests/iggy_cluster.rs` (8: remote
  partitions, standby takeover with nothing lost, graceful handover, leases lost with Valkey
  taken back without restarts, renewals after every connection dropped, a joining node takes
  its share, two nodes die at once, a window waits for a standby); placement and key-store
  copy unit tests; node-to-node requests fuzzed in `iggy_record`.
- Consequences: losing any two nodes loses no pending message (two standbys per partition);
  with fewer live nodes than copies, writes continue on the copies that exist; Valkey sees
  opaque channels and blobs only; the node link is new code with its own tests and fuzz target. DirectLinks for live routing stays an alternative to measure only if the
  Valkey hop shows in the cross-node p99.

## D-0033 — Unsafe exception: a test-only counting allocator

- Date: 2026-11-12
- Status: accepted
- Decided by: agent (constitution: an `unsafe` exception must be measured, reviewed and recorded)
- Context: M3's gate requires proving that steady-state delivery does not allocate per message,
  and keeping the proof in CI. Counting allocations needs a `GlobalAlloc`, which can only be
  implemented with `unsafe`; every Songbird crate forbids `unsafe_code`.
- Options considered: `dhat` (does the counting inside its own `unsafe`, but adds about eight crates
  to the audit backlog and counts process-wide, so the test's clients would be counted with the
  server); `heaptrack` or valgrind's DHAT (external tools, not a CI assertion; used to attribute the
  sites); our own allocator in a separate test-only crate.
- Decision: `crates/alloc-count` (`songbird-alloc-count`): a `GlobalAlloc` that forwards every call
  to `std::alloc::System` with the caller's own arguments and counts allocations on threads that
  opted in (a const-initialised thread-local flag, two relaxed atomics). Its lint table is the
  workspace's except `unsafe_code = "deny"`, allowed on the one `impl` with a `SAFETY` comment per
  block. No service depends on it; only `tests/e2e` (dev-dependency). Its own test checks the
  per-thread counting; the deep CI tier runs it under Miri. semgrep's `unsafe-usage` rule is waived
  on exactly those four lines (`nosemgrep` with the rule's id), nowhere else.
- Evidence: `tests/e2e/tests/allocations.rs` (budget 5.5 allocations per message; measured 5.20),
  valgrind DHAT attributing each site (report P02-M3).
- Consequences: one reviewed `unsafe` block family, test-only. Any new `unsafe` elsewhere still
  needs its own entry.

## D-0032 — Milestone 3: thread-per-core runtime, device directory, inboxes, metrics, compio

- Date: 2026-11-12
- Status: accepted; the runtime choice confirmed by the owner (2026-11-12: "let's stick with
  tokio")
- Decided by: agent, by benchmark (master prompt §4: "benchmark X against Y, decide by p99 and
  throughput")
- Context: M1 and M2 ran `delivery` on one current-thread Tokio runtime: one core.
- Hardware for every number below: AMD Ryzen 9 7950X (16 cores, 32 threads), 30 GiB, Linux
  7.3.1, Rust 1.99.1; NVMe with btrfs (zstd); loopback; same session. Load generator on other
  physical cores than the server.
- Decisions:
  - **Runtime** (`crates/runtime`): one OS thread per worker, pinned to its own CPU
    (`sched_getaffinity` order, so `taskset` and cgroup cpusets confine it), each running a
    current-thread Tokio runtime; one listener per worker with `SO_REUSEPORT` (`socket2`), bound
    on the main thread before workers start. Pinning uses `rustix` (already in the graph, safe
    API) instead of `core_affinity` (adds `num_cpus`, unmaintained since 2023). No new crates.
    `[delivery.runtime] workers` (0: every allowed CPU), `pin`, `backlog`, `storage_threads`.
  - **Storage runtime**: the mailbox runs on its own multi-thread runtime (`storage_threads`,
    default one per Iggy partition), so partition writers run in parallel beside the delivery
    cores; on the main thread they capped a node at about 216,000 messages/s and fell to 165,000
    with 8 cores.
  - **Device directory: papaya** (`bench/directory`, own lockfile; 200,000 devices, 98 %
    lookups, 2 % attach/detach churn):

    | Threads | Mutex<HashMap> | papaya | scc 3.8.8 | dashmap 6.2.1 |
    | --- | --- | --- | --- | --- |
    | 1 | 44.9 M ops/s | 29.8 M | 36.7 M | 39.0 M |
    | 4 | 11.3 M (p99 3.7 µs) | 112.4 M (p99 80 ns) | 100.8 M (80 ns) | 100.7 M (90 ns) |
    | 8 | 7.6 M (p99 8.5 µs) | 215.9 M (90 ns) | 187.2 M (81 ns) | 181.4 M (100 ns) |
    | 16 | 4.8 M (p99 30.6 µs) | 362.6 M (211 ns) | 134.9 M (381 ns) | 127.9 M (421 ns) |

    papaya has the highest throughput and the best p99 from 8 threads up (its p99.9 is 0.6–0.8 µs
    from epoch reclamation; scc's 0.1–0.5 µs); already in the graph through the Iggy SDK, vet
    exempted. Routing reads the session handle under papaya's guard without cloning it.
  - **Cross-core inbox: tokio mpsc kept.** At 2 M messages/s spread over 8 cores: p99 6–22 µs for
    tokio mpsc, 7–160 µs for crossbeam with a `Notify`, 0.87 ms for kanal; flat out, tokio and
    crossbeam both about 22–35 M msgs/s, kanal 13–15 M with 2–11 % drops. tokio mpsc needs no
    extra crate and is async-native; sessions keep their per-session bounded inboxes.
  - **Metrics: per-core shards** (`songbird_telemetry::sharded`): one value per core on its own
    128-byte line, summed at scrape; workers name their shard at start.
  - **compio: not adopted (D-0028; owner's decision).** Same sockudo-ws echo, 512 connections,
    4 in flight, 256 bytes (`bench/runtime-echo`): per-core Tokio 176,000–178,000 round trips/s
    on 1 core and 717,000–718,000 on 4; compio (io_uring) 180,000 and 745,000–748,000: +2–4 %,
    p99 alike. Against it: io_uring on the internet-facing service (a large kernel attack surface
    with a history of privilege-escalation bugs, and the seccomp relaxation the Iggy container
    already needs), a second runtime per core (the Iggy SDK is Tokio-only), compio is pre-1.0 with
    breaking minor releases. Revisit with io_uring against epoll in M7.
- Consequences: throughput scales with cores (report P02-M3: 70,600 messages/s on 1 core to
  626,000 on 8 with the in-memory mailbox); the Iggy curve and its limits are in the report.

## D-0031 — Mailbox deletion on acknowledgement: puncturable keys, then physical deletion within minutes

- Date: 2026-11-12
- Status: accepted (owner delegated: "I am letting you handle this like a Proton co-founder")
- Decided by: agent, under the owner's standing delegation for security and privacy calls
- Context: with D-0029 an acknowledged envelope left the index at once but stayed on disk, in
  the clear form the client sent (MLS ciphertext, plus its recipient device and `seq`), until
  its Iggy segment was deleted: about 14 hours by default. The owner asked for deletion on
  acknowledgement and "deleted after delivery too somehow", and for Songbird to be behind
  nobody. Iggy, like any append-only log, cannot remove one message from a segment.
- Options considered:
  - **Keep plaintext records, delete segments sooner.** Shorter segments and expiry only move
    the bound; a quiet node keeps its active segment for hours; no deletion at ACK time.
  - **A store with in-place deletes** (FoundationDB, as Signal uses, or Valkey). A delete there
    is logical: the bytes stay in the storage engine until its compaction, and in the SSD until
    garbage collection. It would also give up Iggy's throughput (D-0029).
  - **One random key per message in a key table.** Deletion is exact, but the key table grows
    and is rewritten per message: the same in-place-delete problem moved to a smaller file.
  - **Puncturable encryption (chosen).** Every record sealed under keys derived from a
    Goldreich–Goldwasser–Micali tree per time window; an ACK punctures the leaf, which removes
    the ability to derive it from anything kept. The key state is small when ACKs arrive in
    order and proportional to the pending messages otherwise. The log keeps only ciphertext
    that nothing can open.
- Decision (`crates/mailbox/src/iggy/{keys,sealed}.rs`):
  - **Sealed records** (record format version 3). Each window (10 minutes) has a random metadata
    key and a GGM tree of depth 24 (16.7 M slots; PRG: AES-256 on four counter blocks, aws-lc-rs).
    Each entry (envelope, recipient device, `seq`) is sealed under its own leaf key (AES-256-GCM,
    used once, so a constant nonce); a shared group body has its own slot, punctured with the
    record's last entry; each remote part of a multi-partition send has its own slot, punctured
    once stored on its partition. Record metadata (idempotency tag and fingerprint, times, MLS
    group and epoch, ACK checkpoints, counter snapshots) is sealed with the window's metadata key.
    The associated data binds every slot to its partition, window and position.
  - **Deletion on acknowledgement.** The ACK is written to the log first (merged into the next
    store append, or alone on the ACK tick), then the leaves are punctured in memory, and the key
    store on disk follows within `key_interval` (1 s): from then on nothing on the node — log,
    key store, master key together — can decrypt the entry, its recipient or its `seq`
    (`acknowledged_messages_cannot_be_decrypted_even_with_every_key` opens every record of every
    partition with every key on disk and finds the acknowledged messages in none). The log's ACK
    records are the authority: after a crash, replay punctures again.
  - **Key store** (one directory per partition, under `key_dir`, sealed with the node's master
    key, a 256-bit secret given by SecretRef). Slots written since the last write leave the tree
    for individual keys (a "mark"), so out-of-order ACKs cannot blow the tree up; those keys are
    kept in pages of 1,024 slots. A write is copy-on-write: changed pages go to new files named by
    the writer's epoch and the write's generation, then the head (windows, trees, marks, the page
    list with each page's generation and key count) replaces the old one atomically (fsync,
    rename, fsync of the directory), then the replaced files are deleted. Load refuses the store
    if any listed page is missing, sealed for another place or generation, or holds another number
    of keys: a lost page would otherwise make pending messages look acknowledged
    (`start_up_refuses_a_lost_key_page`). A new window is in the store before any record sealed
    with it is appended (invariant 1).
  - **Fencing and key uniqueness.** A new writer opens a fresh window (random keys) and writes
    the key store with its producer epoch before it appends anything; an older writer's writes are
    then refused (`KeyError::Fenced`, the writer stops as when Iggy fences it). Replay also marks
    every replayed record's slots as used. Found by the end-to-end restart run (174 messages lost):
    the key store lags the log by up to `key_interval`, a restarted writer handed out slots already
    used after the last write, so a new message got the same leaf key (and constant nonce) as an
    old one and acknowledging the old one destroyed the new one
    (`a_restart_never_reuses_key_slots` fails without the fix). Writes are serialised, so an older
    change set never lands after a newer one (a race found while making the store incremental: the
    periodic write and a new window's write could land out of order and drop the window). Window
    ids should carry the writer's epoch before M4 runs two writers at a handover.
  - **Physical deletion within minutes.** Pending entries older than `relocate_after` (15 min)
    are re-sealed forward by compaction (every minute); the low-water offset follows; a window
    is destroyed (metadata key and tree) once all its records are below it; Iggy deletes sealed
    segments below it after `message_expiry` (10 min), with 16 MiB segments. Delivered ciphertext
    leaves the disk about 25 minutes after delivery plus the time to fill a segment (on a quiet
    node, hours: still unopenable from the first second).
  - **Idempotency in its own topic** (`{topic}-idem`): the keyed tag, the recipient-set
    fingerprint (HMAC, server secret), the time and the log offset; no content, no device. Kept
    7 hours (6-hour retry window plus margin) so the mailbox log is not held for the idempotency
    window. A retry after delivery is a replay that returns `seq` 0 for the entries already
    acknowledged (nothing left to route).
- Evidence:
  - Correctness: 15 Iggy live tests (3 consecutive clean runs), 16 end-to-end invariant tests
    on Iggy, key-store unit tests (punctures, out-of-order ACKs, page rewrites, crash between
    pages and head, lost and misplaced pages, destroyed windows, fencing), the `iggy_record` fuzz
    target. End to end through `delivery` (report P02-M2 addendum): steady 1,000–80,000/s
    offered, reconnect storm, Iggy frozen for 8 s, restart: the checker found no loss,
    duplicate or reordering.
  - Cost of sealing (bench `STORE=iggyprod`, random envelopes, same machine, base = main
    `819d07e`): on this disk both versions are fsync-bound and indistinguishable (1,200–17,000
    sends/s for both, run to run); on tmpfs (CPU-bound ceiling) 341,000 against 432,000 sends/s
    at 128 senders (0.79×) and 428,000 against 863,000 at 1,024 senders (0.50×). Writer time at
    1,024 senders: append 67 %, sealing 14 %, applying 10 %, planning 4 %. One GGM expansion
    costs 136 ns; sealing a 256-byte entry 181 ns.
  - Key-store cost (release build, this disk): with 1 M pending entries the store is 36 MB; a
    write after 100 scattered ACKs replaces 100 pages (3.6 MB), holds the state lock 1.8 ms and
    takes 80 ms. The first, whole-file design rewrote 36 MB and held the lock 25 ms on every
    write (every 50 ms): about 720 MB/s of writes, found by measurement before merging.
  - Measurement note: the comparison benchmarks of M2 sent constant-byte envelopes; this disk is
    btrfs with zstd, which compressed them almost away, so plaintext stores looked several
    times faster than with real (incompressible) ciphertext. `bench/stores` and the load
    generator now send random bytes; M2's disk numbers are optimistic (report addendum).
- Consequences:
  - Ahead of the field as far as public documentation goes: Signal deletes a delivered message
    from its database (FoundationDB), WhatsApp and Threema delete on delivery; in each the
    bytes remain in the storage engine and the SSD until compaction and garbage collection.
    Here they are unopenable within about a second and gone from the log within minutes.
  - **The key store is part of the mailbox.** Losing `key_dir` (or the master key) loses every
    pending message: the log alone cannot be read. It must be on the same persistent disk as
    the node (not tmpfs), never in backups (a backup would keep keys that ACKs destroyed), and
    the master key in the secrets store (D-0010). A restored Iggy backup without its matching
    key store does not start (runbook).
    **Owner decision (2026-11-12): accepted** ("i accept the backup decision"): key stores are
    never backed up; a node that loses its disk loses its undelivered messages until M4
    replicates partitions, as the master prompt's beta targets allow (undelivered envelopes may
    be lost on total server loss; clients resend on a new `store_generation`).
  - **Limits.** Overwritten and deleted files can survive in SSD flash until garbage collection,
    so an attacker with the raw flash and the master key might recover an older key page: the
    data volumes must use full-disk encryption with a key that never touches the disk
    (Prompt 13 deploy work, issue to file). Keys in memory are wiped on drop, best effort.
    Record sizes, times and partitions stay visible in Iggy's message headers until the segment
    is deleted.
  - Sealing halves the CPU ceiling of a partition writer (above); the disk, not the CPU, bounds
    a node today. M3 (thread-per-core) should pipeline the writer (seal the next batch while the
    current one appends).
  - Write amplification: pending entries are rewritten every 15 minutes (relocation), and the
    key store writes about 36 bytes per new pending entry plus the pages its ACKs touch.
  - MSRV raised to Rust 1.95 for `File::lock` (D-0030 note).

## D-0030 — The official Apache Iggy SDK, and what it brings into the tree

- Date: 2026-11-12
- Status: accepted (owner: "hope you use official iggy sdk")
- Decided by: owner
- Context: the Iggy mailbox (D-0029) needs a client. The agent proposed its own minimal TCP client
  (as for SurrealDB, D-0025) because the SDK has no optional features: every transport (TCP, QUIC,
  HTTP, WebSocket) is compiled in, with `quinn`, `reqwest`, `tungstenite`, `ring` and 236 crates in
  all (154 new to the workspace). The owner chose the official SDK.
- Decision: `iggy = "=0.12.0"` (pinned with the server image 0.10.0), used over TCP only.
  - **Crypto and TLS stay on aws-lc-rs.** The SDK's TCP/TLS path installs aws-lc-rs as rustls's
    provider itself (`links/dial.rs`); our connection code installs it as the process default
    before the SDK builds any TLS configuration. `ring` is compiled in for QUIC (never enabled)
    and for request identifiers in the protocol layer; it is not used for our TLS or crypto.
    Proposed constitution wording in Open owner decisions.
  - **Logs (invariant 6).** The SDK logs server addresses and names at several levels. The crates
    `iggy`, `iggy_common` and `iggy_binary_protocol` are forced off in every log filter
    (`songbird_telemetry::SILENCED_TARGETS`, applied after the configured filter); the mailbox
    logs every SDK failure itself as a numeric error code. `inv6_no_identifiers_in_logs_or_metrics`
    captures at TRACE through the production filter.
  - **Supply chain.** `cargo vet`: 153 crates newly exempted (`supply-chain/config.toml`), four
    existing exemptions raised from safe-to-run to safe-to-deploy (`borsh`, `borsh-derive`,
    `fastrand`, `proc-macro-crate`), imports now fully audit 156 crates. Audit first: `iggy`,
    `iggy_common`, `iggy_binary_protocol`, `ring`, `bytemuck`. `cargo deny`: per-crate licence
    exceptions for `foldhash` (Zlib) and `webpki-roots`/`webpki-root-certs` (CDLA-Permissive-2.0,
    the Mozilla root list), both permissive; no global allow changed.
- Consequences: a large dependency tree for one TCP protocol; the SDK tracks the server, so
  upgrades move together (the SDK README: mixed versions and rolling upgrades are unsupported).
  Our own client stays an option once Iggy's protocol is stable (1.0).
- Note (2026-11-12): `iggy =0.12.0` needs Rust 1.95; the workspace MSRV (`rust-version`) is
  raised from 1.88 to 1.95 (1.88 was declared but never checked), which D-0031's key store also
  needs (`File::lock`). The pinned toolchain (D-0001) is newer and unchanged.

## D-0029 — Mailbox on Apache Iggy

- Date: 2026-11-12
- Status: accepted (owner: "go with iggy, build it for production")
- Decided by: owner, after the comparison below; design by agent
- Context: SurrealDB capped a node at about 7,000 end-to-end messages/s (D-0027). The owner asked
  to compare Apache Iggy with Redis/Valkey and take "the best and fastest".
- Evidence: same `Mailbox` trait and closed-loop workload for all stores, every write fsynced
  before the store answers, ACK deletes included, client-style idempotent retries, 8 s per run,
  two interleaved rounds, a `seq` check after each run (96 runs, all gap-free and duplicate-free).
  SurrealDB 4.0.1 (SurrealKV `sync=every`), Valkey 9.1.3 (AOF `appendfsync always`; one instance,
  and four sharded by device), Iggy 0.10.0 (topic `durability = persisted`, 4 shards); servers on
  CPUs 4–7. On this machine's disk (btrfs, 0.5–3.6 ms per fsync) and on tmpfs (no fsync cost:
  each store's own ceiling). Sends/s, best of two rounds:

  | Workload | SurrealDB | Valkey ×1 | Valkey ×4 | Iggy | Iggy, tmpfs | Valkey ×4, tmpfs |
  | --- | --- | --- | --- | --- | --- | --- |
  | 1 sender | 273 | 1,403 | 1,346 | 368 | 8,868 | 26,313 |
  | 128 senders | 6,272 | 36,261 | 42,346 | 15,612 | 444,717 | 259,046 |
  | 1,024 senders | 7,088 | 42,378 | 123,670 | 153,128 | 1,410,584 | 337,594 |
  | 10-device sends, 128 senders (entries/s) | 7,271 | 93,156 | 81,500 | 163,044 | 1,909,177 | 348,316 |
  | 100-device groups, 64 senders (entries/s) | 3,458 | 160,031 | 242,598 | 647,467 | 4,766,768 | 548,448 |

  Iggy has the highest ceiling by far and wins whenever batches form; Valkey has the lowest
  latency for a lone send. On this disk both have poor tails from btrfs fsync stalls: Iggy's
  p99.9 sits at 0.4–0.7 s from 16 senders up, Valkey's varies from 0.02 to 0.9 s. The reference
  hardware (Prompt 13) decides the tail. Script and raw output:
  `bench/stores` (`stores-matrix` runs reproduce it).
- Decision (production design, `crates/mailbox/src/iggy`):
  - **Log and partitions.** One topic, `partitions` partitions (default 4); a device belongs to
    one partition by a hash of its ID. One writer task per partition owns that partition's state:
    each device's last and acknowledged `seq`, the index of pending entries (log offsets, not
    ciphertext), idempotency tags (8-byte prefix to offset, about 30 bytes per send, verified
    against the record on a hit) and MLS epochs. Requests queued during an append form the next
    batch (natural group commit). Our own record format inside Iggy messages (`record.rs`,
    bounded decoder, fuzz target `iggy_record`).
  - **Durability.** Topic `durability = persisted`: Iggy fsyncs before it confirms; a send is
    acknowledged only after that (invariant 1).
  - **One writer per partition (fencing).** Each writer is an idempotent Iggy producer with a fixed
    id and a new epoch at every start, recorded in the log. Iggy refuses older epochs
    (`ProducerEpochFenced`): a second process cannot corrupt `seq`s; the fenced node reports not
    ready. A batch whose outcome is unknown is resent with the same producer sequence and written
    once. One delivery node per topic until M4 adds partition ownership across nodes.
  - **Multi-partition sends.** A send's home partition is its MLS group's, else the partition
    holding most of its recipients (so a 1:1 send or a send to one account is usually one
    append; a first version keyed the home by the idempotency key, which made almost every send
    two appends and flooded the re-driver after a restart, found by the end-to-end run). The home
    record holds the home devices' entries and the other partitions' parts; the parts are then
    stored on their partitions under the same tag (a send without a key gets a random internal
    tag).
  - **Idempotency.** Each tag is stored with a fingerprint (SHA-256, 16 bytes) of the send's whole
    recipient set; a reused key is a retry only when both match, otherwise reason 7. Reuse is
    detected wherever the new send shares a partition with the earlier one; a reuse for devices
    on entirely different partitions is stored as a new send (it never suppresses a message). A re-driver completes parts that failed,
    in the process after 2 s and after a restart from recent home records. A send is refused
    with nothing stored, or recorded and eventually stored for every recipient, without relying
    on the client to retry.
  - **MLS ordering.** The epoch check runs on the group's home partition writer; one commit per
    epoch wins (`mls_commits_are_ordered_by_epoch`).
  - **Start-up.** Each partition is replayed from its low-water offset to rebuild the state. A
    record that does not decode stops the start (`IggyMailboxError::Unreadable`): skipping it
    would lose counters and reuse `seq`s. Found by the end-to-end run: a first build skipped
    unreadable records with a warning, the record format then changed without a version bump,
    684,229 records were skipped, counters restarted and the clients dropped every new message
    as already seen (the checker reported them lost). The record version is now 2 and bumped
    on every format change.
  - **Compaction (every minute), off the write path.** Entries older than 30 days are dropped
    from the index (invariant 3); a compactor task reads the pending entries older than
    `relocate_after` (1 h) on its own connection, many records per poll, and the writer copies
    them forward in batches of about 1 MiB (at most 100,000 entries per pass); a counter snapshot (every
    device's last and acknowledged `seq`, MLS epochs, the producer epoch) is written, so no `seq`
    is ever reused although old records go; the low-water offset (an Iggy consumer offset, which
    also stops Iggy deleting segments past it) moves up to the oldest record still needed (pending
    entries, the 6-hour idempotency window, incomplete parts). Iggy deletes sealed segments below
    it after the topic's `message_expiry` (8 h).
  - **Container.** Iggy 0.10 needs io_uring; `deploy/compose/iggy-seccomp.json` is Docker's
    default profile (moby/profiles `seccomp/v0.1.0`, Apache-2.0) plus `io_uring_setup`,
    `io_uring_enter`, `io_uring_register`, nothing else. HTTP, QUIC and WebSocket listeners off;
    TCP with TLS on the private address (server-authenticated TLS and the root password; Iggy
    has no client certificates).
  - SurrealDB keeps its mailbox backend for development and comparison; deployments require Iggy
    (configuration validation).
  - **Amendment (2026-11-13, owner): Podman for development.** Under Podman (the macOS development
    machine's engine) Iggy could not start: Fedora's SELinux policy denies io_uring to containers,
    and compose sends `iggy-seccomp.json`'s contents where Podman's compatibility API expects a
    path. `cargo xtask compose` detects Podman (`docker version` names the Podman Engine;
    `SONGBIRD_COMPOSE_PODMAN=0|1` forces it) and adds `deploy/compose/compose.podman.yaml`, which
    runs the Iggy container alone with `label=disable` and `seccomp=unconfined`, keeping
    `no-new-privileges` and the loopback-only port. Development only: servers run Iggy under
    Docker with the strict profile (Ansible, unchanged). Evidence: on Podman 6.1.4 (Fedora CoreOS
    VM, kernel 7.2.7) all six compose services healthy; the Iggy mailbox suite (16), the M5 gate
    on Iggy (2) and the invariant tests on Iggy (16) pass.
- Evidence (correctness): `crates/mailbox/tests/iggy_live.rs` (10 tests: seq rules, idempotency
  across partitions, 1,000-device shared body, MLS ordering, 32 concurrent senders gap-free,
  restart rebuilds state and fences the old writer, compaction keeps counters across a restart,
  expiry, bulk ACKs, the re-driver in process and after a restart); the 16 end-to-end invariant
  tests on Iggy; record and state unit tests; fuzzing.
- Consequences:
  - **Deletion is not immediate on disk.** An acknowledged envelope leaves the index at once and
    the disk when its segment is deleted: by default up to about 14 hours (6-hour idempotency
    window plus 8-hour segment expiry). SurrealDB deleted on ACK. Shorter windows trade against
    the retry horizon (D-0021); owner to confirm (Open owner decisions). **Superseded by D-0031:**
    records are sealed under puncturable keys, an acknowledged entry is unopenable within about
    a second and its segment deleted within minutes (relocation after 15 minutes, 10-minute
    segment expiry, idempotency in its own topic).
  - Iggy is pre-1.0 (an Apache top-level project since August 2026); its storage format changed
    between 0.9 and 0.10, so upgrades need a migration plan (runbook).
  - Every pending entry costs about 32 bytes of memory in its writer, every device about 80
    bytes, every idempotency tag about 30 bytes; record payloads are cached up to `cache_mib`.

## D-0028 — Milestone 3 runtime candidates: per-core Tokio and compio

- Date: 2026-11-11
- Status: decided: stay on per-core Tokio (owner, 2026-11-12: "let's stick with tokio"), after the
  M3 measurement (D-0032: compio +2–4 % on an echo benchmark). io_uring against epoll is measured
  again in M7 (master prompt), on the reference hardware
- Decided by: owner suggestion, recorded by agent
- Context: the owner pointed out that sockudo-ws supports compio for true thread-per-core. The
  constitution locks "per-core single-threaded Tokio runtimes"; a different runtime is a
  locked-stack change.
- Decision: M3 builds both behind a feature: per-core current-thread Tokio with `SO_REUSEPORT`
  (the locked stack) and compio (io_uring/completion based; sockudo-ws `compio-runtime` feature,
  its own split streams). Decided by p99 and throughput on the same hardware; the owner approves
  any switch. Things to check first: compio's maintenance and release cadence, how the SurrealDB
  RPC client and Valkey (`redis-rs`, Tokio-only) run beside it (likely a Tokio side runtime per
  core or per node), and that the M2 flamegraph's kernel share (syscalls, softirq) is what
  completion I/O removes.
- Consequences: no runtime change before the benchmark.

## D-0027 — SurrealDB mailbox: one writer, cached counters with compare-and-set, bulk statements

- Date: 2026-11-11
- Status: superseded for deployments by D-0029 (the SurrealDB backend remains for development)
- Decided by: agent
- Context: master prompt §4: per-device `seq` in the same transaction as the write, group commit,
  batched ACK deletes, "measure SurrealDB writes per second early: it sets the ceiling".
- Evidence (AMD Ryzen 9 7950X, Linux 7.3.1, SurrealDB 4.0.1 in podman pinned to 4 cores,
  SurrealKV with `sync=every` on NVMe/btrfs; `crates/mailbox/examples/commit_bench.rs`;
  report P02-M2):
  - SurrealQL costs 0.1–1.5 ms per statement; the in-memory engine is barely faster than the
    durable one, so execution, not fsync, dominates (a bare durable one-row create is 0.9 ms).
  - First design (one transaction with `FOR` loops and closures computing `seq`s server-side):
    7.7 ms per lone send, 3,900 sends/s peak.
  - Final design: 3.3 ms per lone send, 12,000–14,000 one-recipient sends/s peak (256 per
    transaction), about 20,000 mailbox entries/s for group fan-out; a 1,000-device shared send
    takes 51 ms (554 ms before).
  - End to end through `delivery` (store, deliver, ACK delete) the node saturates at about
    7,150 messages/s; the checker passes in steady, reconnect-storm and SurrealDB-pause runs.
- Decision:
  - **Durability**: SurrealKV, `surrealkv:///data/songbird.db?sync=every` (compose, Ansible):
    every commit is fsynced before the mailbox answers (invariant 1). v4.0.1 opens `rocksdb:`
    paths as SurrealKV anyway, logging the sync mode, which is checked at start in the logs.
  - **One writer task per process** owns every write: store batches and ACK deletes are serial,
    so they never conflict with each other. Batches form from whatever queued during the
    previous commit (`max_wait` 0 measured best at every load; up to 256 sends).
  - **Counters**: `seqctr:[device].last` is cached in the writer; the writer computes every
    `seq`, record ID and row; one bulk `INSERT … ON DUPLICATE KEY UPDATE last = IF last =
    $input.prev { $input.last } ELSE { THROW }` advances counters only where they still hold
    the cached value. Another writer (a second node) makes it throw; the writer reloads and
    retries, so a `seq` is never reused or skipped. Acknowledgements live in `ackctr`, written
    only by ACK flushes (an early design that kept both in one record aborted every store and ACK
    transaction against each other: 55 s for a 1-second test).
  - **Statements per batch**: idempotency `INSERT`, counter `INSERT`, optional bodies, mailbox
    rows; a duplicate idempotency key fails the batch with `AlreadyExists`, the writer answers
    the replays and retries the rest; an MLS commit runs alone with its epoch check.
  - **ACK deletes**: merged per device, flushed every 50 ms (or at 4,096 devices) in one
    transaction: explicit entry IDs since the previous ACK, shared-body reference counts of the
    entries that went (bodies deleted at zero), `ackctr`. Queued ACKs are taken on every writer
    wake-up (found under load: a send-biased loop starved and then dropped them).
  - **Capacity** (`max_per_device`) is a soft limit from cached counters; it guards storage, it
    is not an invariant.
- Consequences: one writer per node caps the store at one transaction in flight; M3 tries
  several writers sharded by device (a send to devices of several shards goes to one, the
  counter guard keeps the others correct). Group fan-out is bounded by SurrealDB's per-row cost
  (~40–50 µs). TiKV (the master prompt's later cluster) may change every number here.

## D-0026 — Send path: device lists, shared bodies, MLS commit ordering

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: master prompt §5 `send` (device lists, idempotency, MLS ordering) and Prompt 2's
  "shared bodies for group fan-out".
- Decision:
  - **Wire**: `Send` gains a flags byte after the idempotency key: `0x01` MLS commit (followed
    by `group [16]`, `epoch u64`), `0x02` shared body (`count × device_id`, then one
    `len u32 | body`). Unknown flags are refused. New rejection reason 8 `StaleEpoch`
    (not retryable as is). Protocol v1 changed before any client shipped.
  - **Device lists**: every addressed device must exist (unknown ones are `extra`) and a send
    that addresses an account must address all its devices except the sender's own
    (`missing`); the answer is `SendResult` status 2 `DeviceMismatch` and nothing is stored.
    Accounts come from the static directory (an `account` per device, default: its own) until
    the identity service (Prompt 3) owns devices and key versions (`stale` stays empty until then).
  - **Shared bodies**: one `body:[id]` record per send with a reference count, one compact
    `mailbox:[device, seq]` entry per device linking to it; the server routes the same `Bytes`
    to every connected recipient. Deleted when the last device acknowledges or after 30 days.
  - **MLS ordering**: `mls_group:[group].epoch` compared and advanced in the same transaction
    as the store; exactly one of several concurrent commits from one epoch wins, the others get
    `StaleEpoch` and nothing stored. Who may commit to a group is Prompt 5's (group membership).
- Evidence: `tests/e2e` `send_path_device_lists_shared_bodies_and_mls_ordering`;
  `crates/mailbox/tests/surreal_live.rs` (`shared_body_is_stored_once`: 1,000 devices, one body,
  1,000 entries without ciphertext, body deleted after the last ACK;
  `mls_commits_are_ordered_by_epoch`: 10 concurrent commits, one wins); proto vectors.
- Consequences: senders learn the device list of an account they write to (as with Signal and
  WhatsApp); the server learns group IDs and epochs (16 opaque bytes chosen by clients).

## D-0025 — SurrealDB client: our own minimal RPC client, not the official SDK

- Date: 2026-11-11
- Status: accepted (owner may overrule)
- Decided by: agent
- Context: the mailbox needs SurrealDB from Rust. The official SDK `surrealdb` 4.0.1 with only
  `protocol-ws` and `rustls` pulls 264 crates (geo, argon2, a second WebSocket stack,
  tokio-tungstenite, webpki roots…), more than the whole workspace's tree, each needing a vet
  audit or exemption.
- Options considered: the SDK; HTTP `/sql` with JSON (binary envelopes do not survive JSON); our
  own client over the WebSocket RPC with CBOR.
- Evidence: the protocol was specified from the 4.0.1 sources (`surrealdb-rpc-4.0.1`
  `request.rs`, `response.rs`, `method.rs`; `surrealdb-types-4.0.1/src/cbor/convert.rs` for the
  tags; the SDK's `engine/remote/ws` for cross-checks) before writing code;
  `crates/surreal/tests/live.rs` against the pinned server (bytes, record IDs, per-statement
  errors, 200 pipelined requests); CBOR property tests and RFC 8949 vectors; fuzz target
  `surreal_cbor` (30 s, 1.46 M runs, no crash; nightly 10 min).
- Decision: `crates/surreal` (no new dependency): a bounded CBOR subset codec (definite lengths,
  depth 64, lengths checked against remaining input before allocating, trailing bytes refused)
  and a pipelined RPC client over `sockudo-ws` (subprotocol `cbor`, `/rpc`, `signin` as root,
  `use`, `query`), TLS through rustls with the internal CA. Server error messages can quote
  record IDs: `Display`/`Debug` show only the kind. Root credentials for now; a least-privilege
  database user is Prompt 12's.
- Consequences: we track SurrealDB's RPC protocol ourselves (pinned server version; live tests in
  CI's compose job catch drift).

## D-0024 — Milestone 1 decisions compared with Signal and WhatsApp; changes adopted

- Date: 2026-11-11
- Status: accepted
- Decided by: agent (the owner delegated D-0018, D-0020 and D-0021: "see how others would do
  that, like WhatsApp and Signal; if you have better ideas, do them")
- Context: the M1 gate report asked the owner to rule on three proposals.
- Evidence (primary sources, read 2026-11-11):
  - Signal-Server `main`, `websocket/WebSocketConnection.java`: one reactive stream per device
    from the message store; "new message" events only wake the reader; at most 256 messages sent
    and not acknowledged (`MESSAGE_SENDER_MAX_CONCURRENCY`); a slow client is never actively
    disconnected; a device connecting elsewhere is closed with 4409. The previous design
    (until 2024–2025) used a "new message available" flag plus a re-read of the store, the same as
    our lag flag. No server-side send idempotency: clients drop duplicates (libsignal
    `DuplicateMessageException`; Signal-Desktop dedupes by sender and timestamp). Devices
    authenticate the WebSocket with HTTP Basic and a random per-device token stored as a salted
    HKDF hash (`auth/SaltedTokenHash.java`): a bearer secret, no channel binding.
  - WhatsApp Encryption Overview (2026-10-30), "Transport Security": Noise Pipes with Curve25519;
    the client authenticates with a per-device static key pair and the server stores only the
    public key; Noise binds that authentication to the session by construction. The document
    does not say how retries are deduplicated or how slow clients are handled.
  - RFC 9266 (`tls-exporter` channel binding) is used by XMPP SCRAM-PLUS (XEP-0440); no messenger
    found using it with TLS, because WhatsApp gets the property from Noise.
- Decisions:
  1. **D-0020 accepted, plus a bounded un-acked window.** Keep "store is the truth, notifications
     are hints, a full inbox means re-read the mailbox" (Signal's earlier design). Add Signal's
     in-flight bound: at most `max_unacked` (default 256) envelopes sent and not acknowledged per
     connection; delivery pauses at the limit and resumes with a drain on the next ACK. This
     bounds memory per session regardless of socket progress. The write-stall close (4100) stays
     as the last resort, with the timeout raised from 10 s to 30 s for mobile networks (a stalled
     reader holds nobody else up).
  2. **D-0021 accepted, hardened.** Signal keeps no server-side idempotency, so our record is
     extra; it now holds HMAC-SHA256(server secret, key) instead of the key, lives 6 h (the
     client's retry horizon) instead of 24 h, and is scoped to the recipient devices: the same key
     for other recipients is refused (`SendResult` reason 7, not retryable) and stores nothing.
     Apps still drop duplicates by the message ID inside the envelope (as Signal's clients do),
     which covers retries after 6 h.
  3. **D-0018 accepted, with TLS channel binding.** A separate per-device Ed25519 key matches
     WhatsApp's separate static key and is stronger than Signal's bearer token (the server holds
     only public keys). The signed transcript now ends with the 32-byte RFC 9266 TLS exporter
     (label `EXPORTER-Channel-Binding`, no context), which gives what Noise gives WhatsApp: a
     relay that terminates TLS (misissued certificate, interception proxy) cannot reuse the
     device's signature on its own session to the server. TLS must therefore end at `delivery`
     itself (no TLS-terminating load balancer in front; `SO_REUSEPORT` spreading is in-process).
- Evidence for the changes: `tests/e2e` `unacked_window_bounds_in_flight`,
  `tls_connection_works` (a valid signature without this session's binding is refused with
  4000); `crates/mailbox` `retried_send_is_stored_once` (keyed hash, recipient scope);
  `crates/proto/tests/vectors.rs` (new transcript vector).
- Consequences: protocol v1 changes before any client ships (transcript, reason 7). Revisit
  the Noise alternative only if TLS termination ever has to move off the delivery host.

## D-0023 — Autobahn conformance: two passes, image pinned by digest

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: the M1 gate requires the Autobahn suite to pass against `delivery`'s own WebSocket
  configuration. The Songbird endpoint is binary-only and authenticated, so the suite runs against
  `songbird-delivery-autobahn`, an echo server built from the same upgrade code and
  `ws::ws_config` (same limits, timeouts, buffers, no compression). Production limits refuse
  messages over 1 MiB (invariant 7); the suite sends up to 16 MiB.
- Options considered: run everything and accept failures; raise the production limit; two passes.
- Evidence: `cargo xtask autobahn` (wstest 0.8.2, `crossbario/autobahn-testsuite@sha256:519915fb…`,
  run with podman 5.8.9 on the development machine, report P02-M1): production pass 493 cases,
  274 OK, 3 INFORMATIONAL, 216 UNIMPLEMENTED (groups 12 and 13, permessage-deflate, deliberately not
  offered), 0 FAILED; the 24 cases with 4–16 MiB messages (9.1.4–6, 9.2.4–6, 9.3.\*, 9.4.\*) are
  excluded there and run in the second pass with the limit raised to 16 MiB: 54 of 54 group-9
  cases OK. Run without the exclusion, those 24 are FAILED: the connection is failed on the frame
  header, before buffering.
- Decision: `cargo xtask autobahn` runs both passes, fails on any other outcome, and CI runs it on
  every push (`autobahn` job, reports kept 30 days). Docker or podman, whichever is installed.
- Consequences: a regression in framing, UTF-8 validation, close handling or fragmentation fails
  CI. Revisit if compression is ever offered (it should not be: ciphertext does not compress).

## D-0022 — Load generator v0, delivery checker and the milestone 1 baselines

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: M1 gate: "checker passes; first baseline numbers versus Sockudo".
- Decision: `tools/loadgen` drives the real `songbird-client` (one client task per simulated
  device), sends 1:1 traffic at a fixed total rate to random peers, acknowledges every delivery,
  and runs the checker (`tools/loadgen/src/checker.rs`): nothing lost, nothing delivered twice,
  `seq` strictly increasing and gap-free, per-sender FIFO, nothing unexpected. Each run tags its
  payloads with a random run ID, so messages an earlier run left in a mailbox are reported
  (`stale_from_earlier_runs`) instead of miscounted. The `reconnect` scenario drops one random
  connection every 20 ms and every connection at once halfway through. `echo` measures raw
  WebSocket round trips against any echo server. `tools/loadgen/bench/m1.sh` reproduces every
  gate number with the server pinned to CPU 0 and the load generator to CPUs 8–15.
- Baseline choice: the sockudo-ws library's own `simple_echo` example (3.1.1, built from the
  registry source, `TOKIO_WORKER_THREADS=1`) against `songbird-delivery-autobahn` (our upgrade and
  configuration, current-thread runtime), same client, same machine. The Sockudo *server* speaks
  the Pusher protocol (channels, HTTP publish API); a like-for-like driver is milestone 3 work,
  when `delivery` runs on all cores. **Owner decision (2026-11-11): the library baseline is
  accepted for M1.** The Pusher-protocol driver (`songbird-loadgen pusher`) stays for a later
  comparison against the Sockudo server (5.2.0, `sha256:802c27d7…`) if wanted.
- Evidence: report P02-M1 (AMD Ryzen 9 7950X, Linux 7.3.1, Rust 1.99.1).
- Consequences: every later load, chaos and failover run uses the same checker.

## D-0021 — Milestone 1 stand-ins: in-memory mailbox and in-process router; idempotency keys

- Date: 2026-11-11
- Status: accepted (idempotency record hardened by D-0024)
- Decided by: agent
- Context: M1 builds the session algorithm "on an in-memory mailbox"; SurrealDB is M2 and Valkey
  routing M4.
- Decision: `songbird-mailbox` defines the `Mailbox` trait (`store_batch`, `fetch_after`,
  `ack_up_to`, `expire_older_than`, `store_generation`) and ships `MemoryMailbox`;
  `songbird-router` defines the `Router` trait (`attach`, `detach`, `route`, `route_ephemeral`) and
  ships `LocalRouter`. Both stand-ins use one `std::sync::Mutex` each: a lock between socket read
  and socket write, which the constitution forbids on the hot path. It is accepted only for these
  stand-ins and disappears with SurrealDB group commit (M2) and the per-core directory (M3).
  `store_batch` takes the send's idempotency key and stores it with the resulting `seq`s (24 h at
  first; D-0024: keyed hash, 6 h, scoped to the recipients);
  a retry returns the original result (`replayed`) and is routed again (duplicates are dropped by
  the recipient session). The key is 16 random bytes chosen by the client and is not stored with
  the sender's identity. M2 moves it into the same SurrealDB transaction as the envelopes. The
  server's listener runs `expire_older_than(30 days)` hourly until the worker takes it over (M5).
- Evidence: `crates/mailbox/src/memory.rs` tests (gap-free per-device `seq`, never reused, all or
  nothing, retry stored once, expiry, property test of fetch ordering);
  `tests/e2e` `inv8_store_unavailable_rejects_retryably_and_keeps_sockets`.
- Consequences: M1 numbers measure the WebSocket and session path, not storage; the SurrealDB
  write path (M2) sets the real ceiling.

## D-0020 — Session algorithm and backpressure

- Date: 2026-11-11
- Status: accepted (owner delegated; extended with an un-acked window by D-0024)
- Decided by: agent
- Context: master prompt §5 `delivery`: subscribe before drain, deduplicate by `seq`, gaps trigger
  a drain, safety sweep, "bounded per-connection queue; when full, disconnect with a 41xx code".
- Options considered: (a) disconnect when the inbox is full, as written; (b) drop the notification,
  mark the session lagged, drain from the mailbox, and disconnect only when the socket itself
  stops accepting writes.
- Evidence: `services/delivery/src/ordering.rs` (`Cursor`, property test
  `every_seq_once_in_order`: random stores, dropped, duplicated and late notifications, inbox
  overflow, any page size: the socket sees every `seq` once, in order); `tests/e2e`
  `inv2_per_device_order_without_gaps_or_duplicates` (inbox of 8, four concurrent senders, a dropped
  connection) and `inv5_slow_client_never_slows_anyone_else`.
- Decision: (b). The router never blocks: `try_send` into a bounded inbox (default 256); on full
  it sets a lock-free lag flag and wakes the session, which drains the mailbox after its cursor.
  Ephemeral events use a separate lane (default 32) and are simply dropped. A socket write or
  flush that makes no progress for `write_timeout_ms` (default 10 s) closes the connection with
  4100 and a retry hint. Under (a), a session that is merely busy draining after a reconnect storm
  would be disconnected and reconnect into the same storm; under (b) it catches up, and nothing
  waits on it either way. The session attaches before its first drain; live `seq = cursor + 1` is
  sent inline, `seq ≤ cursor` dropped, anything else drains. Writes are fed and flushed once per
  wake-up (up to 64 live envelopes per batch). The safety sweep runs every 120 s ± 20 % per
  session (1 s while the store is failing).
- Consequences: invariant 5 holds without disconnect storms. Timers are Tokio timers per session
  for now; M3 measures a per-core sweep against them.

## D-0019 — Wire protocol v1: hand-encoded hot frames, prost control frames, close codes

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: master prompt §5 (client wire protocol), `docs/PROTOCOL.md` §1–§3.
- Decision: one WebSocket binary message per frame; type byte then big-endian fixed-width fields;
  hot frames hand-encoded (`Send`, `Ack`, `Ephemeral`, `Deliver`, `SendResult`); control frames
  (`Hello`, `Auth`, `AuthOk`, `Error`, `DeviceMismatch`) are protobuf via `prost` 0.14.5 derive
  on hand-written structs (no `.proto` build step, no `protoc`). Decoders check every length
  against `Limits` before allocating, reject trailing bytes (one encoding per frame) and return
  payloads as zero-copy `Bytes` slices. `Debug` never prints device IDs, keys or payloads
  (`prost(skip_debug)` plus manual impls). Close codes: 4000–4099 never reconnect, 4100–4199
  back off, 4200–4299 reconnect now; retry hint `retry_ms=<n>` in the close reason. Defaults:
  envelope 64 KiB, 1,024 recipients, `Send` 1 MiB, ephemeral 4 KiB, control body 4 KiB.
- Evidence: `crates/proto` unit and property tests (round trips, truncation, trailing bytes, limits
  before allocation, redacted `Debug`, test vectors); fuzz targets `proto_client_frame` and
  `proto_server_frame` (30 s each locally: 3.7 M and 3.0 M runs, no crash; nightly 10 min).
- Consequences: a `Deliver` frame is built by copying the envelope behind a 9-byte header (one copy
  per delivery). M3 removes it (zero allocation per message) by writing the header as its own
  vectored segment.

## D-0018 — Device authentication: Ed25519 challenge signature with aws-lc-rs

- Date: 2026-11-11
- Status: accepted (owner delegated; TLS channel binding added by D-0024)
- Decided by: agent
- Context: master prompt §5 handshake: the device signs a domain-separated string containing the
  nonce and server name.
- Options considered: XEdDSA with the libsignal identity key; a separate Ed25519 device
  authentication key; bearer tokens (forbidden).
- Decision: a per-device Ed25519 authentication key, verified with aws-lc-rs 1.19.0 (already in
  the tree through rustls, so no new cryptography crate). Transcript
  `"songbird.v1/device-auth\0" || len || server_name || nonce[32] || device_id[16] ||
  protocol_version`, server name from the client's own configuration. 32-byte nonce from the OS per
  connection; `Auth` within 5 s (4102 otherwise). An unknown device and a bad signature get the
  same close code (4000) and both run one signature verification (against a dummy key for an
  unknown device), so authentication is not a device-existence oracle. `Auth.last_acked_seq` also
  acknowledges, so a lost `Ack` frame still deletes. Milestone 1 reads public keys from a static
  file (`[delivery.directory] file`), refused by validation in staging and production.
- Evidence: `services/delivery/src/directory.rs` tests; `crates/proto/src/auth.rs` test vector;
  `tests/e2e` `inv9_server_side_authorization` (unknown device, other server name, replayed
  signature, wrong key: all 4000; the client stops instead of reconnecting).
- Consequences: Prompt 3 decides whether the authentication key stays separate from the identity
  key and replaces the static directory with the identity service.

## D-0017 — Dependencies of Prompt 2, milestone 1

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: Constitution: no new dependency without a recorded reason; read the pinned version's
  source first.
- Evidence: APIs used were read in the registry sources of these exact versions before writing
  code: sockudo-ws `handshake::{parse_request, generate_accept_key, build_response}`,
  `WebSocketStream::from_raw_with_leftover`, its `Stream`/`Sink` implementations and `close`,
  `client::WebSocketClient::connect_raw`, `Config`/`ConfigBuilder`, `init_clock`, error variants;
  prost 0.14.5 `Message` and the derive's `skip_debug`; aws-lc-rs 1.19.0
  `signature::{Ed25519KeyPair, UnparsedPublicKey, ED25519}`. `cargo deny` clean (advisories,
  licences, bans, sources); `cargo vet --locked`: 120 fully audited, 3 partially, 76 exempted.
- Decision (version, reason):
  - `sockudo-ws` 3.1.1, `default-features = false`, feature `tokio-runtime` only (locked stack).
    Not enabled: `permessage-deflate` (ciphertext does not compress), `http2`/`http3`/`io-uring`
    (later experiments), `mimalloc` (we install it ourselves). Its `simd` feature is a no-op in
    3.1.1 (SIMD paths are always compiled in). We use our own HTTP upgrade on top of its
    `handshake` module so a wrong path or subprotocol gets an HTTP error, and drive one unified
    stream per connection from a single task: no split, so no lock between read and write.
  - `prost` 0.14.5 (control frames; locked stack).
  - `futures-core`, `futures-sink` 0.3.34: the `Stream` and `Sink` traits only, to poll sockudo-ws
    without `futures-util`.
  - `aws-lc-rs` 1.19.0 as a direct dependency (device authentication; already in the tree).
  - Transitive, new to the lock file: `quanta` 0.13.0 and `raw-cpuid` 11.6.0 (sockudo-ws clock),
    `sha1` 0.11 with `digest`, `block-buffer`, `crypto-common`, `hybrid-array`, `typenum`,
    `const-oid` (the handshake's `Sec-WebSocket-Accept`), `tokio-util` 0.7.20, `prost-derive`
    0.14.5 with `itertools` 0.15 and `either`, and wasm-only crates pulled by `quanta`'s
    `web-sys` dependency (`wasm-bindgen*`, `js-sys`, `web-sys`, `futures-util`, `futures-task`,
    `slab`, never built for our targets).
  - cargo-vet: `either` (cuviper), `rustversion` (dtolnay), `slab` and `tokio-util` (Darksonn)
    are covered by trust entries under D-0016's rule (publishers already trusted); 22 crates are
    new exemptions in `supply-chain/config.toml`, 6 of them wasm-only. Highest-value audits to
    do: `sockudo-ws` (parses every client byte; contains `unsafe` SIMD masking), `prost`,
    `quanta`.
- Consequences: Songbird crates stay `#![forbid(unsafe_code)]`; the `unsafe` in sockudo-ws and
  quanta is a supply-chain risk tracked with the exemptions.

## D-0016 — cargo-vet: trust publishers that two or more imported organizations trust

- Date: 2026-11-11
- Status: accepted
- Decided by: agent (with owner approval; the owner accepted the 57 remaining exemptions as
  a recorded risk for the P01 gate)
- Context: P01 gate item "every pinned dependency verified": `cargo vet` had 38 crates fully
  audited and 129 exempted. The six imported audit sets were current; `cargo vet prune` removed
  nothing.
- Options considered: import the three remaining registry sets (actix, ariel-os, fermyon); trust
  publishers; audit crates ourselves; leave the exemptions.
- Evidence: the three extra sets vetted no additional crate, so they are not imported. `cargo vet
  suggest` showed 70 exempted crates published by people that two or more of Mozilla, ISRG,
  Bytecode Alliance, Google and Zcash trust outright.
- Decision: `supply-chain/audits.toml` trusts, for `safe-to-deploy` until 2027-11-11, the crates
  in our graph published by dtolnay, Kenny Kerr (kennykerr), epage, cuviper, seanmonstar, Amanieu,
  BurntSushi, rust-lang-owner, sunfishcode, alexcrichton, Darksonn, Thomasdezeeuw and the
  `taiki-e/pin-project-lite` GitHub team. A trust entry covers only versions that publisher
  released. Publishers trusted by one organization only (ctz, djc, Manishearth) are not trusted.
  No audits were certified: an audit entry claims a person read the code.
  Result: 110 crates vetted, 57 exempted.
- Consequences: trust entries expire on 2027-11-11 and must be renewed (`cargo vet trust`) or
  replaced. A new version from a different publisher fails `cargo vet` until audited or exempted.
  The 57 remaining exemptions include the TLS stack (rustls, rustls-webpki, ring, aws-lc-rs,
  aws-lc-sys, tokio-rustls, rcgen), the x509/asn1 parsers used by `tools/admin`, tracing, time,
  libc, getrandom, mimalloc and prometheus-client. Burning them down needs human audits or new
  imported audit sets; start with the TLS and allocation paths.

## D-0015 — CodeQL gates on its own SARIF; no code scanning upload

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: both CodeQL jobs failed on PR 17. The job token lacked `actions: read`, which
  codeql-action needs on a private repository, and code scanning is not enabled on this private
  repository (the code scanning API answers 403), so an upload could not succeed either.
- Options considered: enable GitHub Code Security (paid; owner action); drop CodeQL; run CodeQL
  with `upload: never` and gate on the SARIF.
- Decision: `codeql.yml` grants `actions: read` and `contents: read` only, runs analysis with
  `upload: never`, fails the job when the SARIF holds any result (each shown as an annotation), and
  keeps the SARIF as a 30-day artifact.
- Amendment (2026-11-11, owner-approved during P02 M1): `rust/hard-coded-cryptographic-value`
  flags the fixed nonce of the published device-auth test vector (`crates/proto/tests/vectors.rs`,
  `PROTOCOL.md` §13). The gate skips that one rule for files under a `tests/` directory only;
  checked against the run's SARIF (the same rule in `src/` still fails the job). Waived results
  are printed as `::notice` annotations so they stay visible. Unit tests that do not need a fixed
  value use random nonces instead.
- Consequences: no Security tab alerts or dismissal workflow; a false positive is fixed in code or
  excluded in the workflow. If code scanning is enabled later, switch back to uploading and grant
  `security-events: write`. Done in D-0045: the repository is public, so code scanning is free;
  CodeQL still gates on its SARIF and, outside pull requests, also uploads it.

## D-0014 — Hosts: containers on host networking, nftables authoritative, bastion-only SSH

- Date: 2026-11-11
- Status: proposed
- Decided by: agent (awaiting owner approval)
- Context: Prompt 1 security: private network for every internal service, firewall allowing only
  client ports. Docker's default bridge publishes ports through its own NAT rules, which bypass a
  host INPUT policy.
- Options considered: Docker bridge plus `DOCKER-USER` rules; host networking with Docker's iptables
  management off; podman with quadlets; bare systemd units.
- Evidence: `deploy/ansible/roles/firewall/templates/nftables.conf.j2` (default drop, per-role
  public ports, internal ports from the private range only), validated by `nft -c` at deploy time;
  `deploy/tofu/modules/topology/tests/topology.tftest.hcl` proves edge exposes only 443, data
  hosts expose nothing, SSH only from admin ranges, never 0.0.0.0/0.
- Decision: every container uses host networking and binds to the private address (internal
  services) or the public one (client ports); Docker runs with `bridge: none`, `iptables: false`.
  Two firewall layers: the provider firewall (OpenTofu) and nftables (Ansible). SSH: only the
  bastion, only from `admin_cidrs` (held in SOPS); other hosts accept SSH only from the bastion's
  private address. Ansible connects as root with the deploy key (cloud-init disables passwords).
- Consequences: no container-to-container isolation by network namespace; isolation comes from
  users, read-only root filesystems, dropped capabilities and mTLS. Revisit root SSH (owner
  decision above).

## D-0013 — Release pipeline: reproducible, signed, attested; staged rollout with rollback

- Date: 2026-11-11
- Status: accepted (pending first tagged release in CI)
- Decided by: agent
- Context: Prompt 1: reproducible builds, signed artifacts, SBOM per release, staged rollout with
  automatic rollback on failed health checks.
- Options considered: Nix for hermetic builds; a pinned builder container plus path remapping and
  `--locked`; signing with a long-lived key versus Sigstore keyless.
- Evidence: `cargo xtask release --verify` builds every release binary twice in different target
  directories and fails unless all are bit-identical; local run on the development machine is in
  `docs/reports/P01-foundations.md`. `.github/workflows/release.yml` runs the same command inside
  `rust:1.99.1-trixie@sha256:8a4e90c7…` with `cargo-cyclonedx 0.5.10`.
- Decision: release binaries are built in the pinned builder image (`SOURCE_DATE_EPOCH` from the
  commit, `--remap-path-prefix` for the workspace and Cargo home, `-C strip=symbols`, `--locked`,
  toolchain from `rust-toolchain.toml`), verified twice, summed in `SHA256SUMS`, signed with cosign
  keyless (GitHub OIDC), and attested (SLSA provenance; CycloneDX SBOM per binary). Images are
  distroless (`gcr.io/distroless/cc-debian13:nonroot@sha256:cc66d222…`), pushed to GHCR, signed and
  attested. `deploy.yml` verifies signatures (`deploy/bin/verify-release`) before a staged
  rollout: one canary host, then 25 %, then the rest; any failed `/readyz` or a non-zero
  `songbird_telemetry_refused_callsites_total` rolls that host back and stops the rollout
  (`deploy/ansible/rollout.yml`).
- Consequences: reproducibility is proven per build, not assumed. Independent rebuilds by a third
  party are possible with the same image digest and commit. Nix remains an option if the
  container approach ever drifts.

## D-0012 — Internal mutual TLS certificate authority

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: Prompt 1: mutual TLS CA for service-to-service traffic, rotation scripted from day one.
- Options considered: step-ca (online CA), OpenBao PKI, an offline CA in our own admin tool.
- Evidence: `tools/admin/tests/mtls.rs` completes a real TLS 1.3 mutual handshake with rustls
  (aws-lc-rs) using issued certificates and refuses a certificate from another CA;
  `tools/admin/src/ca.rs` tests check key modes 0600, chain layout, and that public names or
  addresses are refused.
- Decision: `songbird-admin ca` (rcgen 0.14.10 with aws-lc-rs). ECDSA P-256. Root CA 10 years,
  key only in `deploy/secrets/<env>.root-ca.sops.yaml` (owner recipient only). Intermediate 1 year,
  path length 0, name-constrained to `songbird.internal` and private/loopback ranges, in the deploy
  secrets. Leaves 30 days (at most 90), one per component per host, `serverAuth`+`clientAuth`.
  `deploy/ansible/rotate-certs.yml` renews leaves inside a 10-day window (or all with
  `force_rotate=true`) and restarts the affected components; site.yml runs it on every build.
  Valkey uses native TLS with required client certificates (TLS 1.3 only); Garage (single-node
  layout applied idempotently by the data role) has its S3 and admin
  APIs sit behind ghostunnel 1.11.5 mTLS tunnels (Garage replaced by RustFS behind one tunnel,
  D-0035); SurrealDB gets server TLS with password auth (it
  has no client-certificate authentication); Songbird services load their certificates when their
  internal listeners arrive (Prompt 2+).
- Consequences: no online CA to attack or keep available. Revisit if certificate volume grows
  (step-ca or OpenBao). Intermediate renewal is an owner task (runbook `mtls-rotation.md`).

## D-0011 — Censorship-resistant proxy

- Date: 2026-11-11
- Status: accepted (link domain open)
- Decided by: agent
- Context: Prompt 1 WhatsApp-parity item: a separately deployable TLS proxy anyone can run,
  forwarding encrypted bytes only, logging nothing, configured by a proxy link.
- Options considered: nginx `stream` with `ssl_preread` (Signal's design); HAProxy (WhatsApp's);
  a small Rust relay.
- Evidence: `services/proxy/tests/relay.rs` (client → outer TLS to the proxy → inner TLS to an
  upstream echo server, 200 KB round trip; unknown SNI refused; silent clients closed at the
  handshake timeout; plain HTTP probes get no HTTP or upstream data); `services/proxy/src/sni.rs`
  property tests and the `client_hello` fuzz target; `services/proxy/src/link.rs` tests and the
  `proxy_link` fuzz target.
- Decision: `songbird-proxy`, Rust with rustls (aws-lc-rs) and Tokio. Outer TLS with the
  operator's certificate (ALPN `h2`, `http/1.1` so it resembles a web server), then route by the
  inner `ClientHello` SNI to an allowlist of Songbird upstreams, then copy bytes both ways with an
  idle timeout. No logging code at all; Docker logging disabled in the operator compose file. The
  SNI scanner is bounded and allocation-free (scratch sized by `max_client_hello_bytes`). Multi-
  thread Tokio runtime (not on the Songbird hot path; operators run it on small VPSes). Links:
  `songbird://proxy#host[:port]` and `https://<web-domain>/proxy#host[:port]`, host in the
  fragment so the web server never learns it.
- Consequences: a single binary and image, no nginx config for operators to get wrong. A client
  using Encrypted Client Hello would expose only the public name to the proxy; the allowlist must
  then list that name. Proxy operators see client IPs (stated in the operator README and threat
  model).

## D-0010 — Secrets: SOPS with age

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: Prompt 1: secrets never in plain files, documented rotation.
- Options considered: SOPS + age; OpenBao.
- Evidence: `deploy/bin/secrets-init` run end to end against a scratch key (report P01): 25 values
  encrypted, CA material decrypts and validates. `crates/types/src/secret.rs` tests: literal
  secrets in config files are rejected at parse time; world-readable secret files are refused;
  oversized ones are rejected before reading.
- Decision: SOPS 3.13.3 with age 1.3.2. Per environment, `deploy/secrets/<env>.sops.yaml`
  (recipients: owner + that environment's CI key) and `<env>.root-ca.sops.yaml` (owner only).
  `.sops.yaml` is generated from `deploy/secrets/recipients/*.txt`. Services never read secrets
  from config files: `SecretRef` is `{ file = … }` or `{ env = … }` only. Local development uses a
  generated, git-ignored `.env` with throwaway values (`cargo xtask dev-env`).
- Consequences: no secret server to run. OpenBao stays an option if dynamic secrets are needed.
  Rotation: `docs/RUNBOOKS/secrets-rotation.md`.

## D-0009 — Infrastructure as code: OpenTofu + Ansible; Hetzner and Scaleway

- Date: 2026-11-11
- Status: proposed (second provider needs owner confirmation)
- Decided by: agent
- Context: Prompt 1: a complete environment at Hetzner and, unchanged apart from provider
  variables, at a second EU provider.
- Options considered: NixOS (needs custom images or nixos-infect on both providers) versus Ansible
  on stock Debian 13; second provider Scaleway, OVHcloud, UpCloud.
- Evidence: `deploy/bin/validate-iac`: `tofu test` plans the beta (one host) and staging (six
  hosts) topologies at both providers against mocked APIs; topology rules tested; `ansible-lint`
  (production profile) and syntax checks pass.
- Decision: OpenTofu 1.13.9 (hcloud provider 1.70.2, scaleway 2.91.0, lock files with hashes for
  linux/darwin amd64/arm64). One provider-independent `topology` module (hosts, roles, private
  addresses from a fixed per-host `index` so adding a host never re-addresses or replaces another,
  public firewall rules) feeds two thin provider modules; environment files
  (`environments/*.tfvars`) are shared and provider files (`providers/*.tfvars`) hold only region
  and machine types. State: S3 backend at the *other* provider, with OpenTofu client-side state
  and plan encryption (passphrase in SOPS). Ansible core 2.21.6 (newest on the CI runner's Python
  3.12), ansible-lint 26.11.0, all Python packages hash-pinned; collections community.docker 5.4.0,
  ansible.posix 2.2.2, community.sops 2.5.1. Scaleway (France) as second provider: mature OpenTofu
  provider with VPC, IPAM and security groups, EU regions only.
  Tool downloads in CI are checksum-verified (`deploy/bin/install-tools`).
- Consequences: one command per provider (`deploy/bin/env-up <env> <cloud>`). The timed rebuild
  at the second provider is the gate drill; it needs the owner's provider accounts.

## D-0008 — Continuous integration: fast and deep tiers, everything pinned

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: Prompt 1: CI running the constitution's quality bar, split into fast and deep checks.
- Decision: CI calls `cargo xtask` so local and CI runs are identical.
  Fast (`ci.yml`, every push and PR): rustfmt; clippy pedantic plus selected restriction lints with
  `-D warnings`; nextest; doctests; rustdoc `-D warnings`; cargo-deny; cargo-audit; cargo-vet;
  service smoke test (every service starts, `/readyz`, `/metrics` audited for sensitive names and
  refused callsites, clean exit on SIGTERM); docker compose environment health; distroless image
  build per service; Semgrep (`p/rust`, `p/secrets`, `.semgrep/songbird.yml`); IaC validation.
  CodeQL (`codeql.yml`, Rust and Actions, security-extended).
  Deep (`nightly.yml`): each fuzz target 10 minutes; ASan and TSan (nightly, `-Zbuild-std`); Miri
  on `songbird-types`; criterion benchmarks; the fast tier on a cold cache.
  Pins: actions by commit SHA (checkout v7.0.1 `3d3c42e5…`, upload-artifact v7.0.2 `cf430e03…`,
  download-artifact v8.0.2 `9000827c…`, rust-cache v2.9.3 `d1527c8f…`, install-action v2.90.3
  `cfdb7ed4…`, codeql-action v4.39.3 `33d7b85d…`, setup-buildx v4.4.1 `f87e5991…`, build-push
  v7.4.0 `c3c9e263…`, login v4.8.0 `8aa5831f…`, cosign-installer v4.1.3 `756fe2d2…`,
  attest-build-provenance v4.2.2 `4d101475…`, attest-sbom v4.1.0 `c6043329…`, setup-opentofu
  v2.0.2 `a1320f89…`). Tools: cargo-nextest 0.9.151, cargo-deny 0.20.2, cargo-audit 0.22.2,
  cargo-vet 0.10.2, cargo-fuzz 0.13.2, cargo-cyclonedx 0.5.10, Semgrep 1.185.0 by digest.
- Consequences: shared runners make nightly benchmark numbers trend-only; decisions use the
  reference hardware (Prompt 13). Amended by D-0045: container images in their own workflow
  (image changes, nightly, on demand) instead of on every push; `cargo xtask workflows` enforces
  the pins, hosted runners only, and where secrets may appear.

## D-0007 — Local and CI environment: docker compose, images pinned by digest

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: Prompt 1: compose for SurrealDB, `valkey-hot`, `valkey-jobs`, Garage, LiveKit, with
  health checks.
- Evidence: `cargo xtask compose up` on the development machine: all five containers healthy;
  SurrealDB refuses unauthenticated queries (403) and accepts the generated root credentials;
  Valkey refuses commands without the password; `valkey-jobs` reports `appendfsync everysec`;
  Garage reports "fully operational" after the single-node layout step; anonymous S3 is refused
  (403); LiveKit answers `OK`.
- Decision: `deploy/compose/compose.yaml`, every image by digest:
  SurrealDB v4.0.1 `sha256:408eb8e5c9436670525e2bc2634b1e50ba74ce1b447eaf0094c35f73b67f9cb6`;
  Apache Iggy 0.10.0 `sha256:176125a0580f526b0fee8b98ccf4ed5f77e243066183243d87282abce4851bf3`
  (added 2026-11-12, D-0029);
  Valkey 9.1.3-alpine3.24 `sha256:bf09d58e96d6b4524a15396b65b242bbe18beebbcc15a04d8ee75ddac62fae0b`;
  Garage v2.5.0 `sha256:677e5b758e4425a325b811c425c026bf35a4bf42f7ddbaa773de3f4fd779a5a5`
  (replaced by RustFS 1.0.5 on 2026-11-12, D-0035);
  LiveKit v1.13.11 `sha256:25cd902de7cacbd5f1f779f6a6ac1eae20ba8f56b0935934ce6b0ab80d1e3d20`;
  ghostunnel v1.11.5 `sha256:65c4e34ec0ee0f30ea1f72b7411ec70a91c32fc50f067a8466ad2adb1e7420f2`
  (deployments). Both Valkeys use `noeviction`: silently evicting registry or rate-limit keys
  would break invariants 4 and 5, so a full Valkey must fail loudly instead. `valkey-hot` has no
  persistence; `valkey-jobs` AOF `everysec`. Host ports 47xxx on 127.0.0.1 (overridable with
  `SB_PORT_*`) to avoid clashing with other local stacks. Credentials are random per machine.
- Consequences: Prompt 2's integration tests start from `cargo xtask compose up`.

## D-0006 — Configuration: TOML plus environment overrides, strict and validated

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: Prompt 1: configuration loading with validation; invariant 7 (bounded input).
- Options considered: `figment`, `config`, a small loader on `toml` + `serde`.
- Evidence: `crates/types/src/config.rs` tests: file then environment precedence; unknown fields
  and unknown override keys are errors; all violations reported at once with dotted paths;
  bounds on file size (checked before reading), override count, value length, key depth;
  multi-line override values rejected; error messages do not echo values. `config_toml` fuzz
  target.
- Decision: own loader (one dependency, `toml` 1.2.1, instead of a framework). Overrides are
  `SONGBIRD__SECTION__KEY=value`; values parse as TOML, else string. Staging and production refuse
  a non-private admin address and non-JSON logs.
- Consequences: no hot reload yet; `arc-swap` reload arrives with the first hot setting.

## D-0005 — Telemetry: non-blocking tracing, callsite redaction, prometheus-client

- Date: 2026-11-11
- Status: accepted for Prompt 1; per-core hot-path counters to be benchmarked in Prompt 2
- Decided by: agent
- Context: Prompt 1: tracing with a non-blocking writer, Prometheus metrics, a redaction layer that
  refuses known sensitive field names (invariant 6).
- Options considered: metrics facade + `metrics-exporter-prometheus` versus `prometheus-client`;
  redaction by rewriting values versus refusing callsites.
- Evidence: `crates/telemetry/tests/redaction.rs` (sensitive events and spans never reach the
  writer; panic mode fails loudly); `metrics.rs` tests (sensitive metric names rejected; exposition
  audit); `admin.rs` test (endpoints, 405, 404, oversized headers rejected). The smoke test checks
  every running service exposes `songbird_telemetry_refused_callsites_total 0`.
- Decision: `tracing-appender` non-blocking writer in **lossy** mode (a full buffer drops lines and
  counts them; logging never blocks a task). The redaction layer decides once per callsite from
  static field names (no per-event cost) and disables the callsite globally. `prometheus-client`
  0.26 (official OpenMetrics client, no exporter framework); admin endpoint on hyper 1.12 HTTP/1
  with header timeout, 8 KiB buffer, 32 headers, 64 connections. Semgrep rules
  (`.semgrep/songbird.yml`) catch sensitive log fields and unredacted IDs at review time.
- Consequences: field names matter; values formatted into the message text are not inspected,
  which is why IDs and secrets redact themselves in `Debug`.

## D-0004 — Dependencies of Prompt 1

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: Constitution: no new dependency without a recorded reason; read the exact pinned
  version's source before use.
- Evidence: APIs used were read in the registry sources of these exact versions before writing
  code (getrandom `fill`, tracing-appender `NonBlockingBuilder`/`ErrorCounter`, prometheus-client
  `Collector`/`DescriptorEncoder`, toml `Table::try_into`, hyper `http1::Builder`, rustls
  `ServerConfig::builder_with_provider`, pki-types `PemObject`, rcgen `Issuer`/`CertifiedIssuer`,
  x509-parser `parse_x509_pem`). `cargo deny` (advisories, licences, bans incl. no OpenSSL,
  sources) and `cargo audit` clean; `cargo vet`: 38 crates fully audited through imported audit
  sets (Mozilla, Google, Bytecode Alliance, ISRG, Zcash, Embark), 129 exempted and listed in
  `supply-chain/config.toml` (burn-down is an open risk, report P01). Reduced to 57 by D-0016.
- Decision (version, reason): tokio 1.54.1 (runtime, locked stack); rustls 0.23.46 + aws-lc-rs
  1.19.0 / aws-lc-sys 0.47.0, tokio-rustls 0.26.6, rustls-pki-types 1.16.0 (TLS, locked stack);
  mimalloc 0.1.52 (allocator, locked stack); tracing 0.1.44, tracing-subscriber 0.3.23,
  tracing-appender 0.2.5 (logging); prometheus-client 0.26.0 (metrics); hyper 1.12.0, hyper-util
  0.1.21, http-body-util 0.1.5, bytes 1.12.1 (admin endpoint); serde 1.0.229, toml 1.2.1
  (configuration); thiserror 2.0.21 (error types); getrandom 0.4.3 (ID randomness straight from
  the OS); hex 0.4.3 (ID text form off the hot path); zeroize 1.9.1 (secrets wiped on drop);
  rcgen 0.14.10, x509-parser 0.18.1, time 0.3.55 (CA tool); clap 4.6.7, anyhow 1.0.104 (CLI only);
  proptest 1.12.0, tempfile 3.27.0 (tests); libfuzzer-sys 0.4 (fuzz crate, outside the workspace).
- Consequences: the server stack takes no OpenSSL (enforced by `deny.toml`).

## D-0003 — Identifiers: 16 random bytes, typed, redacted

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: Prompt 1: IDs as 16-byte random values; invariant 6.
- Options considered: UUIDv4/v7 crates; ULIDs; plain random bytes.
- Evidence: `crates/types/src/id.rs` tests (round trips, wrong lengths rejected without
  allocation, `Debug` prints only the kind); `id_parse` fuzz target.
- Decision: `Id<K>` over `[u8; 16]` from `getrandom::fill`; kinds via `define_id!`; no timestamp
  or host data inside (v7-style IDs would leak creation time); `Debug` redacted, no `Display`;
  hex only through `to_hex_unredacted()`, which Semgrep forbids in log and format macros.
- Consequences: IDs are not time-sortable; ordering uses `seq`, never IDs.

## D-0002 — `crates/service`: one bootstrap for every service

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Context: five services need identical startup, health, metrics and shutdown; Prompt 1 lists
  only `types` and `telemetry`.
- Decision: `crates/service` provides `Service` and `main::<S>()`: CLI (`--config`,
  `--check-config`, `--version`), config load and validation, tracing, metrics, admin endpoint,
  SIGTERM/SIGINT drain with a configured grace period. It runs one current-thread Tokio runtime
  until `crates/runtime` (thread-per-core, Prompt 2) replaces it for the hot path.
- Consequences: Prompt 2 swaps the runtime under `run_service` without touching services.

## D-0001 — Workspace, toolchain and lints

- Date: 2026-11-11
- Status: accepted
- Decided by: agent
- Decision: Cargo workspace (resolver 3, edition 2024, `rust-version = 1.88`); toolchain pinned
  to 1.99.1 in `rust-toolchain.toml` (reproducible builds; bump deliberately and record);
  layout `crates/`, `services/` (delivery, api, push, worker, calls, proxy), `tools/` (loadgen,
  admin), `xtask/`, `deploy/`, `docs/`, `tests/`, `fuzz/` (outside the workspace, nightly).
  Workspace lints: `unsafe_code = "forbid"`; clippy pedantic plus restriction lints
  (`unwrap_used`, `expect_used`, `indexing_slicing`, `panic`, `as_conversions`, `print_*`,
  `dbg_macro`, `todo`, `unimplemented`, `allow_attributes_without_reason`, …); CI denies warnings.
  Release profile: fat LTO, one codegen unit, `panic = "abort"`, stripped; `profiling` profile for
  flamegraphs. The proxy lives in `services/proxy` because it is a deployable binary, though third
  parties run it.
- Consequences: tests may unwrap and index (`clippy.toml`); production code may not.
