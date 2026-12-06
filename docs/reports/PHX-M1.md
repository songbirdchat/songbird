# PHX M1: the core

Milestone M1 of `PHX-plan.md` (D-0190): the runtime, store, vault, HTTP, delivery, the
`Messenger` actor, the platform trait and the FFI crate.

**Result: the gate passes.** Three cores in one test process, with no UI, against the real
`songbird-api` and `songbird-delivery` and the compose stack:

- they register;
- they exchange messages with delivery and read receipts;
- they refuse a stranger's call;
- they hold a 1:1 call with verified hellos, one shared code and audio heard both ways;
- they answer busy and hang up;
- a restarted core keeps its account, messages and keys.

The test passed in 8–10 s on every run (four in a row). Both phone shells start the core and
reach Ready: the iOS simulator and the Android emulator. Decisions D-0194 to D-0201.

## What was done

### 1. `crates/session`: the core (D-0195, D-0196, D-0197)

| Module | What it is |
| --- | --- |
| `core.rs` | `Core::start(platform, config)`: one per process, with or without a screen. It owns a 2-worker tokio runtime, the vault and, once there is an account, the session. Its life is an `Observable<Lifecycle>`: Starting, Ready, Failed(platform, vault or store) or Stopped. Commands: register, send text, chats, messages, mark read, requests, reconnect, calls, stop. Events go on a broadcast channel |
| `actor.rs` | The one `Messenger` on its own thread (`songbird-messenger`) with a current-thread runtime. Jobs run in order; nothing else touches the store. app-core's futures aren't `Send`, which is why (D-0195) |
| `vault.rs` | `songbird-vault.bin`: one AES-256-GCM box under the platform's vault key. Writes are atomic. A file that doesn't open under the key is never overwritten. The data directory is made owner-only on first launch (D-0196) |
| `http.rs` | One client on every platform: hyper over rustls on aws-lc-rs, with Mozilla's roots, kept connections, the proxy (D-0164) and deadlines. Plain HTTP goes only to this machine (D-0197) |
| `net.rs` | app-core's `Net`: signed API calls, uploads and fetches, and sends over delivery, with the NSH app's lessons: reads sent as POSTs retry once, and an unanswered send reconnects |
| `delivery.rs` | The delivery connection (`crates/client`). An envelope is acknowledged only after it is stored. One that couldn't be stored brings a quiet reconnect 20 s later |
| `account.rs` | Registration: the challenge, proof of work on a blocking thread, and the new identity and device keys. Then keys, key packages, the signed device list and the profile are published |
| `calls.rs` | The call controller: policy carried over from NSH without its UI, and hello verification against device lists. Media sits behind `CallMedia`/`Room` (D-0198) |
| `platform.rs` | `Platform::vault_key()`: the Keychain on iOS, the Keystore on Android |
| `endpoint.rs` | Where the backend is. It is validated (URLs, plain HTTP to this machine only, TLS through a proxy) and kept in the vault |

Each test covers its piece: the vault (8), HTTP (TLS against an `rcgen` CA, kept connections,
deadlines), endpoints, wire encodings, call keys and codes, and the core's life (6). In all, 34.

### 2. `crates/songbird-ffi`: the core for SwiftUI and Compose (D-0194)

- **Its own workspace**, because it links call media and with it libwebrtc. It has its own lock,
  `deny.toml`, toolchain file, and a `.cargo/config.toml` that sets `-ObjC` and `target/ffi`.
- **The exported API**:
  - `SongbirdCore.start(platform, config)`;
  - snapshots and streams for the core's state, the account, the delivery link and the call;
  - `events()`;
  - async `register`, `send_text`, `chats`, `messages`, `mark_read`, `is_request`,
    `accept_request`, `start_call` and `answer_call`;
  - `decline_call`, `hang_up`, `set_muted`, `reconnect` and `stop`.
- **On BoltFFI's fast paths:** ids cross as bytes, and state lives in Observables, because
  BoltFFI's streams refuse when full.
- **`media.rs`**: `LiveKitMedia` implements `CallMedia` over `apps/calls-media`. It uses the
  microphone through platform audio, or PCM the process feeds (the tests).
- **`scripts/build-core.sh`** builds from the crate's directory, because Cargo reads
  `.cargo/config.toml` from where it runs. It fetches the pinned libwebrtc per target and names
  the NDK's compilers. For SQLCipher on Android, it builds AWS-LC's libcrypto from the ffi lock's
  `aws-lc-sys`. For Android it also links a copy of libwebrtc
  without its `JNI_OnLoad`, since BoltFFI's glue has one (D-0201). `boltffi.toml` adds the C++
  runtime and the system libraries libwebrtc needs.

### 3. The gate: `crates/songbird-ffi/tests/two_cores.rs` (D-0199)

- **The servers** are the real api and delivery binaries, built from the root workspace and run
  as processes with generated configs:
  - fresh secrets (mode 0600), a SurrealDB database and an Iggy stream of their own per run;
  - **delivery as a one-node cluster on Iggy**, with mTLS node links (a test CA), and the api's
    send path. The api's 1:1 call route needs that path for its contact check.
- **Each core** has its own vault key and data directory, and LiveKit media fed a 440 Hz tone.
- **Steps checked, in order:**
  1. Ready → register → Published → Connected, for alice, bob and carol.
  2. Alice → bob: bob receives it; alice sees Delivered. Bob's chat is a request; he accepts it,
     replies and marks it read; alice sees Read. Chats and history are checked.
  3. Carol (a stranger) calls bob: the server refuses (404, no contact proof) and bob never
     rings. Bob accepts carol and writes to her.
  4. Alice calls bob: Ringing → Incoming → answer → Connected on both sides.
     - Each names the other once their signed hello checks out.
     - The two codes are equal.
     - Each hears the other's tone through the end-to-end encrypted media (frames above 4000
       after the first second).
  5. Carol calls bob mid-call: she gets Ended(Busy), and bob's call goes on.
  6. Bob hangs up: Ended(Hangup) on both sides.
  7. Alice's core restarts over the same vault: same account, history kept, and it sends and
     receives again.

### 4. CI (`ci.yml`, job `core`)

On Ubuntu:

1. libwebrtc for linux-x64 (pinned), plus GLib and libva headers.
2. The ffi workspace's `cargo fmt --check`, clippy `-D warnings` and `cargo deny check`.
3. The compose stack.
4. The api and delivery builds.
5. `cargo test --locked` in `crates/songbird-ffi`, with every setting required
   (`SONGBIRD_REQUIRE_STACK`).

`cargo xtask workflows` accepts the file.

### 5. The phone shells

- **iOS:**
  - `CoreModel` starts the core with the Keychain vault and `CoreConfig` (Songbird's public
    servers; data in Application Support/Songbird, excluded from backup).
  - `project.yml` links what libwebrtc needs (`-ObjC`, `-lc++` and the media frameworks).
- **Android:**
  - `SongbirdApplication` passes `CoreConfig` (data in `noBackupFilesDir/songbird`).
  - The manifest asks for `INTERNET`.

## Checks run for this commit

| Check | Result |
| --- | --- |
| `two_cores` against the compose stack (this Mac, Podman) | passed, 4 runs in a row, 8–10 s each |
| `cargo test -p songbird-session` | 34 passed |
| `cargo clippy -p songbird-session --all-targets -D warnings` | clean |
| `cargo clippy --all-targets -D warnings` in `crates/songbird-ffi` | clean |
| `cargo fmt --check` (session, ffi) | clean |
| `cargo doc -p songbird-session` with `-D warnings` | clean |
| `cargo deny check` in `crates/songbird-ffi` | advisories, bans, licences and sources ok (D-0200) |
| `cargo vet` (root) | passes |
| `cargo xtask workflows` | 6 files follow the CI policy |
| `scripts/build-core.sh ios dev` | device and simulator libraries, Swift bindings |
| `xcodebuild` for the simulator and for the iPhone (signed) | both build |
| iOS simulator (iPhone 18 Pro) | **Ready**: `PHX-M1/ios-simulator-core.png` |
| `scripts/build-core.sh android`, `gradle assembleDebug` | built |
| Android emulator `songbird-pixel` (Android 16, arm64) | **Ready**: `PHX-M1/android-emulator-core.png` |
| `apps/ui` (NSH) | unchanged; `cargo check --locked` passes |

## Not verified, and why

- **The core on the owner's iPhone.** The signed build installed on the iPhone 18 Pro Max
  through VMPal. iOS refused to launch it because the phone was locked ("Unable to launch …
  because the device was not, or could not be, unlocked"). Unlocking needs the owner's
  passcode. To check it, unlock the phone and open Songbird (`chat.songbird.phx`, beside the
  NSH app): it should show "Ready".
- **The `core` CI job.** It hasn't run on GitHub: nothing was pushed, as asked. libwebrtc has
  never been built on Linux in this repository. The apt packages (GLib and libva headers) come
  from webrtc-sys's build script and may need adding to on the first run.
- **Android calls.** libwebrtc's own `JNI_OnLoad` is left out, so BoltFFI's runs (D-0201), and
  its JNI setup must be called before the first call is joined. That belongs with the call
  screens (M4); reaching Ready doesn't touch it.
- **The root `cargo deny`** fails today on curve25519-dalek, url and pin-project-lite. This
  predates M1 (M0's report noted it). The ffi workspace has the fix (D-0200); the root needs the
  same lock refresh and ignore as its own change. `cargo fmt --check` on the root also flags
  `crates/router/tests/valkey_live.rs`, which this branch doesn't touch.

## What M2 must know

- **Pairing the desktop from the phone (the owner's direction, 2026-12-06).** The desktop should
  work as WhatsApp's does: it doesn't register an account of its own; the phone links it. The
  protocol and app-core already have device linking (`backend/link.rs` in NSH). M2 builds it in
  the core as a service (`link_device` on the phone, `accept_link` on the desktop), and M5's
  desktop app opens on a "link with your phone" code instead of onboarding. The core's
  `register` stays for the phone.
- **One core per process; the actor is the only door to the store.** New services add methods
  on `Core` that send jobs (`actor.run`/`actor.with`). Long work (proof of work, uploads,
  thumbnails) stays off the actor's thread: a job delays every job behind it.
- **State in Observables, events on the broadcast** (256 slots). A reader that lags reads the
  store again, as the FFI's `CoreEvent::Lagged` tells screens.
- **The servers for tests.** `two_cores.rs` holds the recipe for a full local backend: the api
  with send, calls and registration, and delivery clustered on Iggy. Each M2 service's headless
  test can reuse it. `scripts/dev-app-backend.sh` has no send path, so 1:1 calls fail there with
  503.
- **Plain HTTP goes only to this machine.** A phone testing against a development backend on
  the LAN (`SONGBIRD_DEV_SERVER` in NSH) is refused by `Endpoint::validate`. M2's onboarding
  needs a decision: development TLS on the LAN, or an explicit development-only exception.
- **Server choice and the app group.** The shells use Songbird's public servers
  (`songbird.chat`). Choosing a server is onboarding's. On iOS, the data directory moves to the
  app group's container when the NotificationService joins (M3).
- **Build:** `scripts/build-core.sh ios|android` is the only supported way to build the phones'
  core. Run Cargo for `songbird-ffi` from its own directory.
- **Simulator builds that touch the Keychain** need signing (`CODE_SIGN_IDENTITY=-`). Unsigned,
  the shell shows "A required entitlement is not present", which is the core's Failed(platform)
  path working.
