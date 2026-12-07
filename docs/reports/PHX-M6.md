# M6: NSH retired, the native move closed

Milestone M6 of `PHX-plan.md`: remove the NSH app (`apps/ui`) where nothing in it is still the
only implementation of something, review the whole move for security, add the native apps to
the threat model, and pass the gate. M6 ends with the owner's approval: nothing here is pushed.

**Result: NSH is removed in a commit of its own, after its design sources moved to `design/`.
The security review found 9 faults worth fixing now and 14 lower ones; all 9 and 8 of the 14 are fixed, and the other 6 are kept with reasons.
The core, the ffi, the desktop and its crates, the iOS app and the Android app build with no
compiler warning or lint, and every test passes. One step of the gate still fails: rustfmt, on
lines unchanged since `a8fd6c6` (on `main` too), left because the owner's rule is never to run
`cargo fmt` (section 7).** Windows
was not built, and Linux was not driven after the last merges, so desktop parity on those two
systems is unchecked. Section 6 says what that means for removing NSH.

Decisions D-0306 to D-0312.

## 1. Commits

On `native-retire-nsh`, from `a8fd6c6` (the end of M5):

| Commit | What |
| --- | --- |
| `e0120e3` build(design) | `design/` holds theme.json, the token and glyph sources, the app icons (Android's adaptive ones too) and the sounds, byte for byte from `apps/ui`; the token generator, the three glyph scripts, the icon renderer, the contrast check and the macOS bundle read them there. The regenerated files change only in their headers |
| `ce843ec` chore(apps) | **The removal, alone, so it can be reverted alone**: `apps/ui`, `apps/android`, `apps/camera` with its two fuzz targets, NSH's iOS packaging and its ScreenShare copy, the phones' modules of `songbird-device`, the NSH skills; every comment, doc, script and lockfile that named them |
| `3257ecd` fix(security) | The review's fixes (section 3) |
| `6903227` build(deps) | Patch updates for advisories published after M5, cargo-vet's publisher records for them, and two ignores with reasons (D-0311) |
| `e9da3fc` fix(calls-media) | The phones' core built with a warning: an unused screen frame rate, now compiled only for the desktop |
| `6f205ac` docs | `docs/THREAT_MODEL.md` §3.29, D-0306 to D-0311, this report's first pass |
| `14c8ba9` fix(core) | The root gate's inherited failures: `push.rs`'s lint, `songbird-e2e`'s build, the two manifest guards |
| `a35e49f` test(fuzz) | `metadata_strip` (finding 9) |
| `96bc883` fix(security) | Findings 1, 4 and 10: the data-protection Keychain, capture protection as a window opens, no tray count while locked |
| `b193a8f` fix(desktop) | The desktop's 57 clippy lints |
| `712eacd` fix(ios) | The Swift warnings; finding 6 |
| `09184b2` fix(android) | The Kotlin warnings; findings 2, 3 and 5 |
| the last commit, docs | §3.29's rows brought up to date, D-0312, this report's second pass |

## 2. Is anything in `apps/ui` still the only implementation?

No. M3 (iOS), M4 (Android) and M5 (desktop) rated every one of the 287 feature IDs. What is
still open, or waits on the owner, on each platform:

| Platform | Open | Open, needs the owner | Done, a part needs the owner |
| --- | --- | --- | --- |
| iOS (M3) | SH-4 | SET-22, GAP-1, GAP-4, GAP-6, GAP-7, GAP-9, GAP-10, GAP-12, GAP-23, MSG-58, MSG-99 | SET-8, ON-14, BK-3, PL-3, PL-6, CL-13, CL-20, NT-2, NT-3, BE-18, BE-27 |
| Android (M4) | SH-4 | SET-22, GAP-1, GAP-6, GAP-7, GAP-9, GAP-10, GAP-23, MSG-58, MSG-99 | SET-8, ON-14, BK-3, PL-3, PL-6, CL-20, NT-2, BE-18, BE-27 |
| Desktop (M5) | SET-21, PL-5, PL-13, DT-7, CL-4, NT-5, BE-6, BE-7, BE-12, BE-21, BE-23, BE-24, BE-25, CO-3, GAP-2, GAP-15, GAP-21, GAP-24, MSG-2, MSG-13, MSG-14, MSG-28, MSG-30, MSG-46, MSG-78, MSG-93, MSG-98 | DT-10, CL-13, BE-22, BE-27, CO-9, GAP-6, GAP-7, GAP-9, GAP-10, MSG-95 | ON-14, BK-3, PL-3, PL-10, BE-18 |

None of these is something NSH has that the native apps lack:

- **SH-4**, the tablet's third column, is the one open item that NSH has. It is layout each
  platform builds its own way, and nothing in the core depends on it. NSH's version stays in git
  at `a8fd6c6`.
- **The desktop's 27 open items** are built and not driven (21), or wait on the backend (4) or
  the core (2). The waits are SET-21 and BE-6, a proxy on an existing account, which NSH didn't
  have either.
- **The "needs owner" items** wait on things NSH never had: signing, store consoles, OAuth apps,
  legal (GAP-1), product calls. NSH's own versions of GAP-1, GAP-6 and GAP-23 were the mocks the
  owner asked to drop.

What the native apps used from `apps/ui` were files, not code: the theme, the token and glyph
sources, the icons and the sounds. Those moved to `design/` first (`e0120e3`), byte for byte.
`tools/gen-tokens` pins the theme's SHA-256, and its icon tests compare every app's copy with
`design/`.

## 3. The security review

Rust core, SwiftUI, Compose and GPUI, against the plan's "Security and privacy" section.

### 3.1 The plan's points

| Point | Finding |
| --- | --- |
| The vault key in the Keychain, Keystore, DPAPI and Secret Service, only in memory | **Held, with faults fixed.** iOS: `AfterFirstUnlockThisDeviceOnly`. Android: a file wrapped by a non-exportable Keystore AES-GCM key. macOS: the login Keychain. Windows: DPAPI. Linux: the Secret Service, or a 0600 file the app tells the person about (D-0283). The core holds it as `VaultKey` (zeroized). Fixed: Linux turned a refused or locked keyring into "no keyring", which could have made a new key and orphaned the vault; Windows ignored a failed write of the wrapped key; DPAPI's plaintext was freed unwiped; the key files were written in place; the phones' `KeyAnswer` printed its key in `Debug` and wasn't wiped (D-0310) |
| rustls on aws-lc-rs everywhere, never OpenSSL | **Held.** `cargo tree -i openssl`, `-i openssl-sys` and `-i native-tls` find nothing in the root, ffi, desktop, device, recorder or calls-media workspace, for every target |
| FFI bindings generated, every input validated | **Held, with gaps fixed.** Swift and Kotlin come from BoltFFI's generator (`scripts/build-core.sh`), and nothing is hand-written. The core checks what crosses into it. Fixed: `share_screen` took any path and deleted what was there before listening; drafts had no length limit; an avatar's size was checked only after encryption |
| No secret crosses the FFI unless a screen must show it | **Fixed.** `backup_settings()` returned the Nextcloud app password and the S3 secret key; now they cross out empty, and an empty one sent back keeps the saved one only for the same address (D-0309). What does cross, on purpose: the recovery key (shown so it can be written down), the PIN and passcode typed in, the link and transfer codes shown. The vault key crosses once, from the platform to the core, and never back |
| BoltFFI, GPUI and their dependencies, each with a DECISIONS entry, passing `cargo deny` and `cargo audit` | **Held, after updates.** BoltFFI: D-0191, with its licence, audit and cargo-vet exemptions. GPUI: D-0192, with the desktop workspace's licence exceptions. The tray, objc2, cpal and symphonia are covered by D-0288 and the entries near it. Advisories published after M5 failed both tools. serde_json, url and pin-project-lite are patched; curve25519-dalek's AVX-512 advisory (no fix in 4.x, backend never built) and chrono's unmaintained notice are ignored with reasons (D-0311). `cargo deny check` passes in the root, ffi and desktop workspaces. `cargo audit --deny warnings`, with the root's config, passes on the root, ffi, recorder and calls-media lockfiles; the desktop's and the device's show unmaintained notices only, all transitive (listed in D-0311) |
| The desktop's development driver and test peer kept out of release builds | **Held, and guarded.** `src/dev.rs`, the test peer (`required-features = ["dev-tls"]`), the file vault key and the development CA are all behind `dev-tls`, which is never on by default. The macOS bundle script now refuses a binary built with it unless `SONGBIRD_DEV_BUNDLE=1`. It isn't tied to `debug_assertions`, on purpose: `scripts/build-core.sh` makes release-profile development builds for phones on a LAN backend (D-0221). CI's release workflow builds no app |

### 3.2 Found beyond the list, and fixed (`3257ecd`)

1. **Notifications under the app lock** (medium). With an app lock on, notices still showed the
   sender and the text unless "Hide notification content" was also on. Now the lock hides both
   (D-0307). Test: `the_app_lock_hides_who_and_what`.
2. **A locked chat opened from its notice** (medium). On iOS and Android, tapping a locked
   chat's notice opened the chat itself, skipping the chat's check. It now opens to the lock, as
   its row does.
3. **Android notice intents could be forged** (medium). The activity takes the notice's intent,
   so another app could name a chat to open. Notices now carry a per-install random token,
   checked in constant time.
4. **The iOS notification extension** started from the push's own content, so any title or
   body the server set would show. It now builds a fresh notice.
5. **Window sharing on Windows and Linux** (medium). "Share a window" shared whichever window
   the system listed first, perhaps another app's, with no picker. It is now offered on macOS
   only, where the system's picker chooses, and refused below the screen elsewhere (D-0308).
6. **A pop-out chat window kept the chat's name as its title while locked.** That title shows
   in the Dock, the window switcher and to screen readers. It now reads "Songbird" while
   locked.
7. **The desktop's copied recovery key stayed on the clipboard.** GPUI can't mark a copy as
   concealed, so the app now clears it after a minute if it is still there. The phones already
   mark it local-only or sensitive, with an expiry.
8. **The iOS recovery sheet** was written to the temporary folder and left there. It is now
   handed to the share sheet as bytes.
9. **The bounds and key-store faults** in section 3.1.

### 3.3 The lower findings (D-0312)

Listed in the first pass of this report; after the owner's "fix everything", fixed where code
can fix them:

| # | Finding | Now |
| --- | --- | --- |
| 1 | macOS kept the vault key in the login Keychain, not the data-protection Keychain | **Fixed**: the data-protection Keychain (this device only, after first unlock), moved from the login Keychain once it reads back the same. An unsigned build keeps the login Keychain (checked on this Mac). The signed app needs a provisioning profile with its application identifier (owner) |
| 2 | Android's Keystore key wasn't in StrongBox | **Fixed**: a new key is made in StrongBox where the phone has one, with a fallback. An existing key stays as it is |
| 3 | Android kept the Web Push auth secret in SharedPreferences | **Fixed**: sealed under a Keystore key of its own; old plain values are sealed and deleted on first read |
| 4 | On the desktop, capture protection reached a new window at the next check | **Fixed**: a window is covered as the app opens it |
| 5 | The privacy cover was drawn over a live accessibility tree | **Fixed on Android**: the content under the lock, and the sheets and dialogs above it, are out of the tree. Android draws no cover of its own: "hide in switcher" is `FLAG_SECURE`. The desktop already hides its content from screen readers while locked |
| 6 | iOS hid the app's tree from VoiceOver only while locked | **Fixed**: under the privacy cover too |
| 7 | `songbird-ffi` allows `unsafe` crate-wide | Kept: BoltFFI's generated code needs it (D-0191) |
| 8 | `dev-tls` isn't tied to `debug_assertions` | Kept on purpose (D-0221); the bundle script refuses a development binary |
| 9 | The core's metadata stripper had no fuzz target | **Fixed**: `metadata_strip`, in the nightly matrix; 788,389 runs in 60 s, nothing found |
| 10 | The tray showed the unread count while locked | **Fixed**: no count while locked |
| 11 | Changing a saved Nextcloud or S3 place asks for the password again | Kept: right for a new host (D-0309) |
| 12 | The desktop's backup form holds the secret in its own process | Kept: no FFI boundary there; the fields are masked |
| 13 | An app with accessibility rights reads what the person reads | No platform prevents it |
| 14 | Unmaintained transitive crates | No vulnerability; they come through GPUI, LiveKit and the Secret Service crate (D-0311) |

## 4. The threat model

`docs/THREAT_MODEL.md` §3.29, "The native apps", awaiting the owner's approval. One row each:

- the vault key read from a platform key store;
- a refused key store making a new key;
- notification content outside the lock;
- a notification or another app opening a locked chat;
- tray, menu bar and pop-out windows while locked;
- screen capture of the app;
- sharing more of the screen than meant;
- accessibility trees;
- a linked desktop left unattended or stolen;
- a development build shipped by mistake;
- a recovery key left behind after it was shown.

The backups row on cloud credentials (§3.27) now says the secrets never come back to the
phones' screens (D-0309).

## 5. What was removed

- **`apps/ui`**: the NSH app. It is the reference at `a8fd6c6`.
- **`apps/android`**: NSH's Gradle host.
- **`apps/camera`**: NSH's camera module. It was built on NSH's platform crates, and no native
  app uses it. Its fuzz targets `jpeg_strip` and `qr_decode` went with it, out of `fuzz/` and the
  nightly matrix.
- **NSH's iOS packaging**: `apps/ios/build-simulator.sh`, `alternate-icons.sh` and its copy of
  `ScreenShare`. The native app has its own, in `apps/ios-native`.
- **The phones' modules of `songbird-device`**: Android, CallKit, push, StoreKit, screen
  sharing, call audio, and the phones' halves of the rest. Swift and Kotlin do these now. The
  crate keeps the desktop's services.
- **The `nsh` and `nsh-design-guides` skills** and `skills-lock.json`.
- **Kept**: everything the native apps or the core still use. That is `design/` (moved, not
  removed), `apps/ios/NotificationService` and `NotifyRules` (the native app's extension),
  `apps/device` for the desktop, `apps/recorder`, `apps/calls-media`, and `apps/vendor`.

## 6. What waits on the owner, and what it means for removing NSH

- **Windows parity is unchecked.** The Windows VM's disk is full (M5). Not built for Windows:
  the desktop itself, the tray, the Run-key login item, and since this milestone the DPAPI fixes.
  `apps/device` passes clippy for `x86_64-pc-windows-msvc` from this Mac, but nothing ran.
- **Linux wasn't driven after the last merges.** The merged source was rebuilt in the VM at the
  end of M5 with no warnings, but not driven. The Secret Service changes in this milestone pass
  clippy for `x86_64-unknown-linux-gnu` and have not run.

What this means: removing NSH takes away the reference for checking Windows and Linux by eye,
not a working Windows or Linux app. NSH's desktop builds were in the same state, and NSH is
still at `a8fd6c6` if a side-by-side check is wanted. **The removal is safe to approve only if
the owner accepts that Windows and Linux parity will be checked against the native desktop
itself, and the feature list, rather than against a running NSH.** If not, `ce843ec` reverts
alone.

Still the owner's, as before:

- signing and notarisation: macOS, Windows Authenticode, iOS and Android release builds;
- a provisioning profile with the macOS app's application identifier, so the signed app keeps
  its key in the data-protection Keychain (finding 1; the code is done, D-0312);
- VoiceOver listened to by ear on the desktop (M5);
- a camera on Windows and Linux (D-0299);
- the store consoles and the App Group / push / Associated Domains provisioning (M3, M4);
- the product calls (GAP-6, GAP-7, GAP-9, GAP-10);
- the legal gate for WhatsApp (GAP-1);
- approval of `THREAT_MODEL.md` §3.29 and of D-0306;
- the core items from M5's report, unchanged.

Follow-ups: only the rustfmt drift (section 7). The rest of the first pass's follow-ups (the
other inherited gate failures, StrongBox, the Web Push secret, the fuzz target) are fixed on this
branch (D-0312).

## 7. The gate

Run on this Mac (macOS, Apple silicon), as `.github/workflows/ci.yml` defines each job, with
libwebrtc from `scripts/fetch-libwebrtc.sh mac-arm64-release`, after the fixes of D-0312. Exit
codes; "clean" means no warnings.

| Job (CI) | Step | Result |
| --- | --- | --- |
| `checks` (`cargo xtask ci fast`) | workflow policy, push-credential scope | pass |
| | rustfmt | **fails, inherited** (below) |
| | clippy `--workspace --all-targets -D warnings` | clean |
| | nextest | 1,210 run, 1,210 pass, 12 skipped (`songbird-e2e` builds and runs) |
| | doctests, rustdoc `-D warnings` | pass |
| | `cargo deny check`, `cargo audit --deny warnings`, `cargo vet --locked` | pass |
| `core` (ffi workspace) | `cargo fmt --check` | **fails, inherited** (`src/android.rs`, `src/lib.rs`) |
| | clippy, and clippy `--features dev-tls`, `-D warnings` | clean |
| | `cargo deny check` | pass |
| | `cargo test` | pass, without the compose stack (below) |
| `desktop` | `cargo fmt --check` | **fails, inherited** (`examples/test_peer.rs` and others) |
| | `cargo build --locked --examples` | builds |
| | clippy `--all-targets -D warnings` | clean |
| | `cargo test`, `cargo deny check` | pass |
| `apps/device`, `apps/recorder`, `apps/calls-media` | fmt check, clippy `-D warnings`, tests | clean, pass. `apps/device` also clippy-clean for `x86_64-pc-windows-msvc` and `x86_64-unknown-linux-gnu` |
| nightly fuzz | `cargo +nightly fuzz build metadata_strip` | builds; 788,389 runs in 60 s, nothing found |
| `ios` | `scripts/build-core.sh ios dev` | builds, no warnings |
| | xcodegen; xcodebuild for the simulator, unsigned, clean | **BUILD SUCCEEDED**, no Swift warning. One linker note: the debug core's `__eh_frame` is over the 16 MB compact-unwind limit, which only slows unwinding in a debug build |
| `android` | `scripts/build-core.sh android` | builds, no warnings |
| | `gradle -p apps/android-native clean assembleDebug` | **BUILD SUCCESSFUL**, no Kotlin warning |

**Left:**

- **rustfmt.** The root's `cargo fmt --all -- --check`, the ffi's and the desktop's fail on lines
  unchanged since `a8fd6c6`, and fail the same way on `main`: `services/api/src/lib.rs`,
  `crates/router/tests/valkey_live.rs`, `crates/session/src/{calls,chats,crash,help,leaving,lib,media,push}.rs`,
  the ffi's `android.rs` and `lib.rs`, and many of the desktop's files. The owner's rule is never
  to run `cargo fmt`, so they are not reformatted here; running `cargo fmt --all` at the root, in
  `crates/songbird-ffi` and in `apps/desktop` clears them, and is the owner's call. Because
  `cargo xtask ci fast` stops at rustfmt, its later steps were run one by one (above).
- **The compose-backed core tests** (CI's `core` job against SurrealDB, Iggy, Valkey, RustFS and
  LiveKit) need `.env`, which agents don't read. The ffi's tests ran without the stack, which
  skips the stack's tests.
