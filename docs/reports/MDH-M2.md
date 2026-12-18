# M2 — Reduce links between requests

2026-12-18 · D-0333, D-0352, D-0354 · **Gate open**

The owner requested M2 on the branch of PR #105 and approved public keys, device-list
proofs, audit and roots reads with a keyed range budget. The client work builds on
PR #105. PR #104 concerns native restart behaviour and is separate.

## What changed

| Surface | Evidence and limits |
| --- | --- |
| Sealed TLS | The same-key sequence A,A,B,B,A opened three connections with zero resumptions, previously one. Ending a burst during an upload forced the next send onto a new connection, previously the old one. Tests in `crates/session/src/http.rs` cover fresh and reused connections. Key reuse still links requests. |
| Directory | The native client checks signed lists immediately and queues a digest per account in SQLCipher. Public reads run separately after a random delay with no credential or signed fallback. A holder of an account ID can obtain its device-list proof and salt. Shared NATs share the public budget. Signature and list version enforcement remain synchronous. Transparency remains advisory. |
| Timing | Independent 250–1,270 ms timers coalesce automatic delivered receipts and schedule linked-device copies. A copy retains its own envelope. The store tests cover changed, expired, deleted and stale messages. The 60-second cutoff is an initial policy. A long suspension can leave a linked device without that best-effort copy. Explicit reads and reconnect flushes can still be correlated. |
| Defaults | Profiles now enable sealed submission by default. Existing configurations with profiles require the shared franking key under `[api.send]` unless explicitly disabled. See [delivery runbook](../RUNBOOKS/delivery.md). The user setting “Only send sealed” remains opt-in. The existing per-pair limits keep nudges identified outside strict mode. |

## Checks

Local macOS, rustc 1.99.1, debug build. Isolated SurrealDB, Valkey and RustFS containers.
The initial connection tests failed on the old behaviour. The two unsigned API tests initially
received 401. The default-setting test initially read false. Final targeted runs passed.

- `cargo test --locked -p songbird-app-core -p songbird-session -p songbird-api -p songbird-send --lib`
  passed 380 tests (126, 172, 47, 35 respectively).
- `cargo test --locked -p songbird-api --test devices_live transparency` passed two live tests.
  The unsigned budget allowed 120 key requests, then refused a roots request with 429.
  Signed reads remained usable. Identity, username and history remained restricted.
- `cargo test --locked -p songbird-e2e --test gate_a2 -- deferred_directory sealed key_transparency`
  passed six live tests with the stack variables from CI. The added test checks zero proof
  reads and zero additional silent sends during two sends, then verifies both queued proofs
  and two ordered laptop copies. The test drives the workers explicitly.
- Clippy with warnings denied for app-core, session, API and e2e libraries and tests,
  workspace formatting, `cargo xtask server-fields`, shell syntax and `git diff --check` passed.

## Symbolic checks

Run `PROVERIF=/path/to/proverif proofs/check.sh` with ProVerif 2.05. The local run used
INRIA's source archive with the SHA-256 from the opam package
(`4871f53c32ab4a04669a060c4886ba5d9080496963fb980a9a62d2c429ceabc4`).
The runner checks six positive results and two intentional negative controls.

- [Hybrid step](../../proofs/hybrid-step.pv) models the D-0136 KDF for one established
  chain transition. Given the old root and next chain key, secrecy holds in the symbolic
  model with either fresh input hidden. Exposing both inputs recovers the control plaintext.
  The model assumes fresh authenticated inputs and ideal KDFs. It does not show how the
  ratchet recovers from compromise or prove computational security.
- [Envelope](../../proofs/sealed.pv) models one honest established session. A hidden sender
  label and payload remain secret and acceptance implies a matching send. The reachability
  control confirms acceptance occurs. This correspondence permits replay.
- [Sender choice](../../proofs/sender-choice.pv) found observational equivalence for two
  possible senders in ideal direct and group ciphertexts under fixed routing and equal
  observable metadata. The MLS ciphertext is abstract. The model omits protocol side
  effects, membership changes, timing, lengths, IPs, retries, receipts and fallback.

These are manually written models. None verifies the Rust binaries, production key handling,
the complete hybrid ratchet or MLS. Prompt 12 and independent review remain open.

## Physical phone and release checks

The [iPhone transport run](MDH-M2-iphone.md) compares the HTTP client at `26657607`
with D-0354 on one phone. Switching access keys on every send incurred a full
handshake each time. This stress case used about 3.6 times the TLS bytes of the
old client. Staying in one chat retained connection reuse.
Both runs completed all 1,120 synthetic requests in total. The unplugged trace
captured whole-phone power rates. Variation during idle phases exceeded the
difference when switching keys, so the battery impact remains uncertain.

The [four-slot experiment](MDH-M2-pool.md) compares D-0354 with a pool scoped by
origin and access key. D-0356 enables it for new TestFlight builds. Other
builds default to one idle connection. Check API connection capacity and p99
under mixed workloads before wider rollout.

### TestFlight directory verification (D-0357)

The earlier local release build lacked the two public keys. Both TestFlight
variants now compile the [public pair](../../config/testflight/kt.json) into the
core. The API and publisher configuration was checked over SSH with host key
verification. Only public keys were exported. The offline release check and
Rust test verify the pair in log, VRF order. The build rejects extra manifest
fields, a changed host and conflicting or incomplete environment overrides.

- Standard app-core and session library tests passed (129 and 174). The
  TestFlight features passed 129 and 176. A 4,097-byte proof decoding test
  exercises the former 2 KiB restriction without raising the generic limit.
- Both local `devices_live` transparency tests passed. The two `gate_a2`
  directory tests passed with first-use configuration and again with the
  test publisher's synthetic public pair compiled in. These cover publication,
  a repeated contradiction, new devices, auditing and deferred verification.
- Both ARM64 Rust libraries contained the public pair from SSH. Cargo enabled
  the four-slot pool and TestFlight pins without development TLS. The single-slot
  rollback feature tree retained the pins. Xcode built the unsigned iPhone Release
  app and three extensions. The `--app` check found the reviewed manifest in
  both Songbird and SongbirdNotify. Swift concurrency and duplicate debug map
  warnings remain. No build was signed, installed or uploaded for this check.

### TestFlight API rollout (2026-12-18)

Before the switch, unsigned key and synthetic device-list reads both returned
HTTP 401. With owner approval, only `services/api/src/kt.rs` and
`services/api/src/lib.rs` changed on the deployed source. The staged API and
crate Rust source hashes matched a local copy of `59c6b95a` with that overlay.
All 46 API unit tests and both transparency integration tests passed on that
copy. The PR branch separately passed 352 library tests across the API,
app-core and session with TestFlight features.

The new image passed the existing configuration check. The previous API image
was retained for rollback. Only the API was recreated. The API, delivery and
worker readiness checks passed, with zero API restarts at the post-deploy check.
The deployment kept the existing sealed-sender setting and connection limit.

- Two external `--live` checks matched both pinned keys. Public roots and audit
  returned 200 for epochs 1 and 2. The AKD auditor verified append-only
  consistency between those returned roots. This alone does not authenticate
  either root against an independently held signed head.
- An unsigned device-list query for the synthetic all-zero account returned
  404 as expected. Unsigned identity, username, history and head remained 401.
  No tester account was queried. A published list on a test account still needs
  verification with the pinned client before wider distribution.
- TestFlight's reverse proxy can put testers in a shared range budget. Monitor
  aggregate throttling as described in the [runbook](../RUNBOOKS/delivery.md).
  The API rollout alone did not change installed apps.

### TestFlight build check (D-0356)

- `scripts/build-core.sh ios` built both ARM64 release libraries and the Swift
  bindings. Cargo recorded `testflight` on the FFI crate and `sealed-pool` on
  the session crate for both targets. Neither included `dev-tls`.
- A local script check inspected the resolved Cargo features for the default,
  explicit TestFlight, release, dev and LAN configurations. Explicit TestFlight
  rejected a development backend. The four-slot HTTP suite passed all 16 tests.
- Xcode 27.3 built the unsigned iPhone Release app and all three extensions.
  Swift concurrency warnings remain. This was the initial unsigned build check.

### Internal TestFlight 0.1.0 (8) on iPhone (2026-12-18)

- Built the TestFlight core from `1acdd9f9` with the iOS build number raised to 8
  for the app and three extensions. Verified all four bundle versions, the signed
  archive, both embedded manifests, the four-slot feature and the live public
  keys. Xcode reported a successful upload for internal testing only.
- Xcode observed the iPhone 18 Pro Max update from build 7 to 8 and launched
  Songbird. The owner confirmed normal startup and connection and reported
  reopening the app manually. After reopening, the same process was present
  across checks spanning more than a minute. No new Songbird crash report
  was listed during the check.
- This confirms installation and startup. Successful verification of a specific
  published device list is not observable in this check. No messages were sent
  as part of the test.

### Local follow-up to build 8 — returning from the background

The branch used for build 8 omitted PR #104's restart fix. After about two
seconds in the background the iPhone app normally closes the store for the
notification extension (D-0342). On reopening, temporary defaults could trigger
two icon changes and briefly show an empty, offline Chats screen.

The local changes bring forward the shared and iOS parts of #104. Store-backed
streams wait for readiness. The app keeps the conversation during the handoff,
loads the saved settings before checking the icon, and ignores stale icon work.

With the store held during startup, the original code emitted icon 0, visible
notification previews and an empty chat list for a test account with icon 1,
hidden previews and an existing chat. This measured the settings stream only.
There is no evidence that a real notification exposed content. The new
`notification_pass` assertions check the first values after reopening, including
the account and connection. The integration test passed against local services.

All 176 session tests and nine FFI unit tests passed. An immediate lock
reacquisition check failed intermittently alongside a test that launches a
child process. Serializing that launch with the check in test code gave 16
consecutive passes of the lock suite. Eight Swift checks with a simulated app
and core covered icon changes across startup and interrupted plan refreshes.
The unsigned iOS Release build passed, including the offline transparency
manifest check for the app and notification extension.

On the owner's iPhone, a separately signed Songbird Check ran the unchanged
`AppIconSync.apply()` with the real iOS icon API and a simulated two-second
settings delay. With Night selected, the successful check count rose from five
to six after a five-second lock and to seven after ten seconds on the Home
Screen. The owner saw no extra alert in either case. Night remained selected
and the test recorded zero writes to the simulated settings. The check had no
access to Songbird's app group or keychain. It did not exercise the full app's
store, chat restoration or notification extension.

### Internal TestFlight 0.1.0 (9) on iPhone (2026-12-18)

The owner subsequently requested a full TestFlight build. The device library
and generated Swift bindings matched the archive inputs. The app and its three
extensions were signed as build 9 with the same identifiers, shared groups
and keychain entitlements as build 8. Both linked transparency manifests and
the public keys on the live server matched the reviewed pair. The app-core and
session suites passed 129 and 176 tests with the beta features enabled.

Apple accepted the internal-only upload. Xcode confirmed the update from 8 to
9 and launched the full app. With Night selected, the owner confirmed that
chats returned normally after a five-second lock and the same conversation
remained visible after ten seconds on the Home Screen, without another icon
alert. No Songbird crash file dated that day was listed. This checks the
reported symptoms. It does not measure delivery timing, verify a device-list
proof on the phone or exercise every app-lock and notification configuration.

### Android 0.1.1 (6) for Play internal testing (2026-12-18)

The Android client also loads saved settings and plan state before launcher
icon sync. This build requires API 33 (D-0358) and targets API 36. It retains
Android's single sealed slot. Its public keys match the same beta server as iOS.

The earlier CI job for PR #106 failed at Android native packaging without a
specific compiler diagnostic. Local arm64 packaging, Kotlin compilation,
release signing and lint succeeded. Lint reported zero errors and 140 warnings,
including 62 redundant SDK checks. The module has no release unit test task.
The signed bundle manifest, both embedded keys and all 692 payload entries
were checked against the expected version, pins and upload certificate.
Bundle SHA-256 `3b0e3144a8e2b037add74c1edb799a2b240bff218baa45e6966abc540bc6ec4a`.
No Android device run was performed.

## Before closing M2

1. Measure full-client battery and data costs with the delivery socket and workers active.
   Record end-to-end delivery latency and repeat on cellular and after suspension.
   The earlier [sealed load results](SEALED-load.md) predate access-key scoping.
2. Verify a published device list with the pinned client, notification timing and delayed
   sync after backgrounding on the supported clients. Review the new defaults, retry
   policy and the choice to retain identified nudges with the owner.
3. Obtain the M2 gate decision. The [M3 plan](MDH-M3-plan.md) begins with a separate
   phone experiment after this gate. The server still stores group membership.
