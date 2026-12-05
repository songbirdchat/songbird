# PHX M0: the trials

Milestone M0 of `PHX-plan.md` (D-0190).

**Result: both gates passed and are recorded.**

- **D-0191**: BoltFFI, by benchmark on the owner's iPhone.
- **D-0192**: GPUI's screen-reader gate, passed on macOS, Windows and Linux.
- **D-0193**: CI builds Swift, Kotlin and GPUI.

The token generator, the repository layout, the icons and CI are in place. Evidence is in
`docs/reports/PHX-M0/`.

## What was done

### 1. BoltFFI against UniFFI (D-0191)

`trials/ffi-bench` is its own workspace, so neither generator joined the main lockfile before
the choice.

- It binds one implementation (`shapes`) of the core's real API shapes twice: BoltFFI 0.32.1
  (`bolt`) and UniFFI 0.33.0 (`uni`).
- The shapes: calls, string arguments, a 1,000-record chat list, async calls on the core's
  runtime, a state stream, platform and vault-key callbacks, and video frames both ways.
- A SwiftUI bench app (`ios/`, built by `build-ios.sh`) ran each binding twice on the owner's
  iPhone 18 Pro Max (iPhone19,7, iOS 27.2.1) through VMPal.
- Release profile as shipped (fat LTO, one codegen unit, stripped); each figure is the median
  of 7 runs.

| Shape | BoltFFI (run 1 / 2) | UniFFI (run 1 / 2) |
| --- | --- | --- |
| no-op call | 1.42 / 1.47 ns | 5.85 / 3.72 ns |
| 64-byte string echo | 170.8 / 173.1 ns | **78.4 / 77.9 ns** |
| chat list, 1,000 records | **122.4 / 123.3 µs** | 862 / 870 µs |
| async call on the core's runtime | 10.8 / 9.53 µs | **4.97 / 5.35 µs** |
| state stream, 100k states | **1.238M / 1.279M per s** | 566k / 574k per s |
| platform callback | **6.45 / 7.14 ns** | 31.4 / 30.9 ns |
| vault-key callback, 32 bytes | **112 / 109 ns** | 141.5 / 143.5 ns |
| frame out, 1280×720 RGBA | **11,720 / 11,569 MB/s** | 2,194 / 2,203 MB/s |
| frame in, 1280×720 RGBA | **29,755 / 29,365 MB/s** | 1,342 / 1,344 MB/s |
| executable | **1,066,240 B** | 1,142,432 B |

Raw lines: `PHX-M0/iphone18-boltffi.log`, `PHX-M0/iphone18-uniffi.log`.

- **BoltFFI wins** what a messenger does most: lists (7×), streams (2.2×), callbacks (5×),
  frames (5–22×), and a binary 6.7% smaller.
- **It loses two shapes**, neither on a hot path:
  - string arguments: 2.2× slower, because they are wire-encoded;
  - async calls: about 5 µs more.
- **Licences and audits:**
  - BoltFFI is MIT; UniFFI is MPL-2.0.
  - cargo-vet: exemptions for the six boltffi crates, with notes. `cargo vet` passes.
  - `cargo deny`: bans, licences and sources pass. `cargo deny` and `cargo audit` both report
    only advisories already in the branch base: curve25519-dalek RUSTSEC-2026-0620 and the
    yanked pin-project-lite 0.2.17.

### 2. GPUI's accessibility gate (D-0192)

`apps/desktop` is its own workspace on Rust 1.100.0, using gpui-kit 0.12.0 and gpui-pre
0.3.15. `src/chats.rs` is a chat list and a conversation wired to AccessKit:

- the chat list as a single-choice list box, and each row (name, place in the list, selected
  state, focus, click);
- a level-1 heading for the open chat;
- a "Messages" list whose items read author, time and text;
- a "Message" field and a "Send" button;
- Tab order.

How each platform was checked:

| Platform | How | Result |
| --- | --- | --- |
| macOS 27.2.1 | `SONGBIRD_AX_CHECK=1 cargo run --example a11y_gate`: reads the NSAccessibility tree in process, as VoiceOver does, presses a chat, checks every element | **Passed** (`PHX-M0/macos-ax-check.log`) |
| macOS, VoiceOver itself | VoiceOver on, its cursor moved through the gate by AppleScript (on for the run, then set back), and its last spoken phrase read after each move | **Read correctly after one fix:** at first VoiceOver didn't say which chat was open and called rows "group"; with the chat list as a single-choice list box it says "Chats list 1 item selected. Climbing group…" (`PHX-M0/macos-voiceover-speech.log`) |
| Linux: Ubuntu 26.04.1, GNOME on Wayland, Orca 50.2, AT-SPI 2.60.4 (VMPal VM) | `tools/atspi_check.py`: reads the AT-SPI tree, as Orca does, clicks a chat through the action interface, checks every element | **Passed** (`PHX-M0/linux-atspi-check.log`) |
| Windows 11 Pro 25H2, build 26200.9974, ARM64 (VMPal VM) | `examples/uia_check.rs`: reads the UI Automation tree from another process, as NVDA does, opens a chat with `SelectionItem.Select`, checks every element and the heading's level | **Passed** (`PHX-M0/windows-uia-check.log`) |

**Two AccessKit bugs were found and fixed inside our tree.** Both crates are vendored under
`apps/desktop/vendor` with `[patch.crates-io]`, their licences, and a `SONGBIRD.md` each.

- `accesskit_macos` gave headings the role string "Heading" instead of `AXHeading`, so
  VoiceOver didn't announce them.
- `accesskit_windows` had no `UIA_HeadingLevelPropertyId`, so NVDA couldn't tell heading
  levels. With the patch, the Windows check reads `HeadingLevel` 1.

Both bugs are still on upstream main. Send the fixes upstream as pull requests, then drop the
vendored copies.

**Desktop audit:**

- `cargo audit`: no vulnerabilities, 8 unmaintained warnings.
- `cargo deny check` passes with `apps/desktop/deny.toml`: the root policy plus 9 per-crate
  licence exceptions, each with its reason. Three crates are MPL-2.0, used unmodified.
- No OpenSSL anywhere.

### 3. The token generator

`tools/gen-tokens` (`cargo run -p songbird-gen-tokens [-- --check]`) reads today's app:

- `apps/ui/theme.json`, unchanged and pinned by SHA-256;
- the numbers the parity checklist records.

It writes three files:

- `crates/design-tokens/src/generated.rs` (Rust, used by the desktop);
- `apps/ios-native/Songbird/Design/Tokens.swift`;
- `apps/android-native/app/src/main/java/chat/songbird/design/Tokens.kt`.

`tests/drift.rs` fails if:

- `theme.json` changes;
- a committed file differs from what the generator writes;
- any Rust, Swift or Kotlin value differs from its source. The test reads `theme.json`
  independently of the generator's own reader to check this.

`tests/icons.rs` checks that every carried-over icon is byte-identical to its source. All of
these pass.

### 4. Repository layout

| Path | What |
| --- | --- |
| `crates/session` (`songbird-session`) | The engine-free core's start: its own Tokio runtime, an `Observable` lifecycle (Starting → Ready / Failed / Stopped), and the `Platform` trait (vault key, zeroized). 8 tests |
| `crates/songbird-ffi` | BoltFFI exports: `SongbirdCore` (start, state, a `states()` stream, stop), the `PlatformHost` callback, typed `StartFailure`. One core per process. 3 tests |
| `crates/design-tokens` | Generated tokens for Rust |
| `apps/ios-native` | SwiftUI shell (XcodeGen). It starts the core at launch from the app delegate, with no screen needed, and hands it a Keychain vault key (`AfterFirstUnlockThisDeviceOnly`). Its screen shows the core's state, using the tokens |
| `apps/android-native` | Compose shell (AGP 9.5.1, Gradle 9.9.1, strict dependency verification). It starts the core in `Application.onCreate`, with a vault key wrapped by an AndroidKeyStore AES-GCM key in no-backup storage |
| `apps/desktop` | GPUI: theme from the tokens, the gate's chat views, AT/UIA checks |
| `scripts/build-core.sh` | `ios [release\|dev]` and `android`: build the core and generate the bindings, which are never committed |
| Icons | iOS asset catalog with AppIcon plus the Night, Paper and Lavender alternates; Android adaptive icons and colours; all 14 desktop icon files. All are byte copies of today's |

`apps/ui` (NSH) has no changes on this branch, and it still builds.

Both phone shells ran on emulators, at the owner's request while they were away. Each shows
the core reaching **Ready** with a real platform vault key:

- `PHX-M0/ios-simulator-core.png`: iPhone 18 Pro simulator;
- `PHX-M0/android-emulator-core.png`: Android 16 emulator. The vault key's hash was the same
  after a relaunch.

### 5. CI (D-0193)

`ci.yml` gained three jobs:

- `ios` (`macos-26`): core, bindings, XcodeGen pinned by hash, `xcodebuild` for the simulator
  with no signing, then the desktop built on macOS;
- `android` (`ubuntu-24.04`): core, bindings, `gradle assembleDebug`;
- `desktop` (`ubuntu-24.04`): fmt, clippy, test, deny.

The workflow policy now allows standard `macos-NN` images, and still refuses `-latest`,
larger and self-hosted runners. `cargo xtask workflows` passes. The new crates and the
generator's tests run in the existing quality bar.

## Checks run for this commit

- `cargo test` passes for songbird-session, songbird-ffi, songbird-design-tokens,
  songbird-gen-tokens and xtask.
- Clippy `-D warnings` is clean for all of them.
- rustfmt is clean for every file on this branch. The one remaining diff,
  `crates/router/tests/valkey_live.rs`, is in the branch base.
- `apps/desktop`: fmt, clippy `-D warnings`, `cargo test` and `cargo deny check` pass.
- `cargo vet` passes. `cargo xtask workflows` passes.
- The `ios` and `android` CI steps ran on this Mac: `build-core.sh`, XcodeGen, unsigned
  `xcodebuild` for the simulator, and `gradle assembleDebug`.
- `apps/ui` builds (`cargo build` in `apps/ui`), and `git status apps/ui` is clean.

## Not verified, and why

- **Spoken output.**
  - Orca: the VM's screen was locked.
  - NVDA: not installed. The Windows VM keeps filling its disk limit while idle, so the owner
    chose to test only on the Mac for now.

  VoiceOver's speech was captured as text, not heard as audio. The Orca and NVDA checks read
  exactly what those screen readers read (the platform accessibility trees) and drive the same
  actions, but their speech wasn't captured.
- **An Android benchmark.** VMPal has no Android phone or emulator, so the numbers are
  iPhone-only. The BoltFFI core itself ran on the Android 16 emulator.
- **CI on GitHub.** The branch isn't pushed, per the brief. The jobs have been checked locally
  and by the policy, not on GitHub's runners. The first run will show whether `macos-26`'s
  Xcode, and the Ubuntu image's NDK and compileSdk 37.1 platform, are present.
- **The phone shells on real phones.** They ran on emulators, as the owner asked for this
  part. The benchmark itself ran on the real iPhone.

## What M1 must know

- **The stream is single-producer, single-consumer.**
  - BoltFFI's `EventSubscription` refuses a push when its buffer (64) is full; the feeder
    retries every 5 ms.
  - `unsubscribe` drops unread events.
  - Keep state in `Observable`s, so a reader can always catch up from `state()`.
- **One core per process** (`RUNNING`). A second `start` returns `AlreadyRunning`, and `stop`
  allows a new one.
- **BoltFFI's two slow paths:** strings are wire-encoded, and async calls are about 2× UniFFI.
  Pass bytes or records on hot paths. Use async only where the core really waits.
- **Swift 6:** BoltFFI's generated Swift isn't strict-concurrency clean, so it compiles as the
  Swift 5 `SongbirdCore` static framework under the Swift 6 app. Report this upstream.
- **Android build:**
  - generated Kotlin goes in `kotlin.directories` (AGP 9 built-in Kotlin);
  - it needs kotlinx-coroutines;
  - compose-bom 2026.11.01 needs `compileSdk` 37 with minor API level 1;
  - arm64 only, for now.
- **iOS simulator builds that touch the Keychain** must be signed, ad hoc at least
  (`CODE_SIGN_IDENTITY=-`). Unsigned, the Keychain refuses with "A required entitlement is not
  present", and the shell shows that as the failure state.
- **App ids:** `chat.songbird.phx` on both phones while the NSH app (`chat.songbird.app`) is
  the reference. Switch in M6.
- **`unsafe_code`:** `songbird-ffi` allows it only for BoltFFI's macro expansion (`deny`, not
  `forbid`). Keep hand-written unsafe code out.
- **Advisories already in the base** fail `cargo deny` and `cargo audit` until curve25519-dalek
  reaches 5.1.0 and pin-project-lite is unyanked or bumped. That is unrelated to M0.
- **Desktop:**
  - Rust 1.100.0 for `apps/desktop` only;
  - the vendored AccessKit patches stay until upstream releases them;
  - `apps/desktop/deny.toml` carries the GPUI tree's licence exceptions;
  - M5 runs `a11y_gate`, `atspi_check.py` and `uia_check` on every screen it adds, plus the
    VoiceOver run.
  - A list where choosing an item opens it (the chat list) is a single-choice `ListBox` of
    `ListBoxOption`s. As `List`/`ListItem`, macOS shows rows as groups, and VoiceOver never
    says which one is open.
