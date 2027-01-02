# Songbird documentation

| Task | Reference |
| --- | --- |
| Build and test a change | [Contributing](../CONTRIBUTING.md) · [Test suites](../tests/README.md) · [Mobile QA](qa/README.md) |
| Implement a client | [Protocol](PROTOCOL.md) · [Wire codecs](../crates/proto/src/) · [Content schema](../crates/content/proto/content.proto) |
| Review data exposure | [Threat model](THREAT_MODEL.md) · [Server field inventory](server-fields.toml) · [Security policy](../SECURITY.md) |
| Judge server latency | [Directory, routing and mailbox measurements](reports/2026-12-30-server-latency.md) |
| Simulate delivery | [Simulator, website engine and lab](simulation/README.md) · [Latest report](reports/2026-12-26-website-and-simulator.md) |
| Run a deployment | [Infrastructure](../deploy/README.md) · [Runbooks](RUNBOOKS/README.md) · [Release checks](VERIFY.md) |

## Where to start

- For a delivery failure, trace the [message lifecycle](#message-lifecycle) and
  compare the observed close code with the [delivery runbook](RUNBOOKS/delivery.md).
- For a format change, run the [codec tests](PROTOCOL.md#13-test-vectors) and
  check the [compatibility rules](PROTOCOL.md#12-versioning-and-compatibility-rules).
- For performance work, select a [benchmark](../bench/README.md) and record
  the workload, environment and baseline before changing the implementation.
- For a delivery, receipt or group change, run `cargo xtask sim verify` and add a
  [scenario](../tests/simulation/scenarios/) for the case.
- For a UI change, check [design tokens and accessibility](design/README.md)
  and record the affected journeys in the [QA matrix](qa/README.md).

## Architecture

Clients share [app-core](../crates/app-core/), which handles message encryption,
the local encrypted store, and the outbox. [Session](../crates/session/) coordinates
network requests, delivery, calls, and state updates. The mobile apps call Rust through
[generated bindings](../crates/songbird-ffi/). The desktop app uses Rust directly.

| Service | Boundary |
| --- | --- |
| [API](../services/api/) | HTTP routes for accounts, devices, key material, group operations, media, and settings |
| [Delivery](../services/delivery/) | Authenticated WebSocket sessions, recipient validation, durable sends, and acknowledgements |
| [Worker](../services/worker/) | Background processing, account deletion, and storage cleanup |
| [Push](../services/push/) | Wake-up notifications and provider credentials |
| [Calls](../services/calls/) | Room coordination, access tokens, and LiveKit events |
| [Billing](../services/billing/) | Purchase verification and subscription tokens |
| [Proxy](../services/proxy/) | Optional transport proxy and content relay |

### Message lifecycle

1. The client resolves the recipient’s devices, verifies the directory material, and
   persists outgoing work locally. A retry reuses the logical message’s idempotency key.
2. The [send path](../crates/send/) checks authorization, rate limits, and the recipient
   set. A changed device list requires the client to reconcile keys before retrying.
3. The [mailbox](../crates/mailbox/) records the encrypted envelopes. A successful
   response establishes server acceptance. Recipient delivery and read receipts are
   separate events.
4. The [router](../crates/router/) wakes connected sessions. A device can recover
   from missed notifications by draining its mailbox on reconnect.
5. The recipient persists the message and acknowledges its highest contiguous sequence.
   The server removes acknowledged entries. The [retention rules](PROTOCOL.md#35-retention)
   distinguish mailbox access from physical log reclamation.

Private groups use [a separate log](PROTOCOL.md#6-private-groups-v1). Review
[recovery procedures](RUNBOOKS/private-groups.md) before testing interrupted changes.

## Native clients

Build from the repository root. Install `protobuf-compiler` on Debian or Ubuntu,
or `brew install protobuf` on macOS. The host needs `protoc` even for cross builds.
The mobile build script uses the BoltFFI CLI and
bindgen versions pinned in [CI](../.github/workflows/ci.yml). It fetches the pinned
WebRTC build and writes generated files under `target/boltffi/`.

### iOS

Use macOS with Xcode and XcodeGen. For an Apple silicon simulator build, run

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
scripts/build-core.sh ios dev
xcodegen generate --spec apps/ios-native/project.yml
xcodebuild -project apps/ios-native/Songbird.xcodeproj -scheme Songbird \
  -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath apps/ios-native/build CODE_SIGNING_ALLOWED=NO build
```

### Android

Use the Android SDK, NDK, CMake, JDK, and Gradle versions from the Android job.
Set `ANDROID_HOME` and `ANDROID_NDK_HOME` to the local installations.

```sh
rustup target add aarch64-linux-android
scripts/build-core.sh android
gradle -p apps/android-native assembleDebug
```

### Desktop

Follow the [desktop build instructions](../apps/desktop/BUILDING.md) for platform
libraries, WebRTC, packaging, and media tools. The desktop workspace has its own
lockfile. All three clients share [design assets](../design/README.md).
