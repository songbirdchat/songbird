# PHX — Native apps on a Rust core (the Phoenix path): plan, milestones and the owner's questions

- Date: 2026-12-05
- Asked for by: the owner, after the phone tests of D-0189 and the lock-screen analysis
  (`LOCK-plan.md`): "phoenix path it is. i am sick of mixing native code with nsh and missing
  things from nsh and their immature ecosystem".
- Status: **approved by the owner on 2026-12-05** ("aprove all"), every recommendation, with
  two conditions (D-0190):
  1. **The same colour scheme.** The native apps use today's colours exactly, from today's
     `theme.json` (see "The design system, once").
  2. **The same app icon.** Today's icon (`apps/ui/assets/icon/icon.png`, `icon-macos.png`)
     and the four icons the person can choose (Songbird, Night, Lavender, Paper; D-0179:
     `apps/android/src/main/res`, `apps/ios/alternate-icons.sh`) carry over unchanged on
     every platform. The in-app glyphs stay today's set (`apps/ui/src/ui/icons.rs`, Lucide
     shapes).
  3. **No feature implemented to this day is missed.** `PHX-features.md` lists every feature
     of today's app. Each platform's milestone ticks it line by line, and a platform reaches
     parity only when every line is ticked or the owner has dropped it in writing.
- Base: `verify-checklist` at `beb237e` (D-0189).
- Supersedes: `LOCK-plan.md`. Its engine-free core is this plan's M1, and its call answering
  on a locked phone is part of M3 and M4.
- Way of working (as earlier plans): one branch and PR per milestone. Each gets commits, tests,
  a report `docs/reports/PHX-Mn.md` and decision records. An independent security review comes
  before each gate, and nothing is merged without the owner.

## The decision

Songbird leaves NSH. In its place:

| Platform | UI | Talks to the core through |
| --- | --- | --- |
| iOS | SwiftUI (UIKit where SwiftUI falls short) | BoltFFI's Swift bindings (an xcframework) |
| Android | Jetpack Compose | BoltFFI's Kotlin bindings |
| macOS, Windows, Linux | GPUI (Zed's framework), in Rust | direct Rust calls, no bindings |

One Rust core holds everything that isn't drawing:
- accounts, messages, groups, calls, settings, media, backups and plans;
- the store, the network and the cryptography.

The UIs draw, take input and use the platform's own APIs: CallKit, PushKit, CameraX,
ReplayKit, notifications, the photo library.

This is the architecture of Discord's Phoenix rebuild (GPUI desktop, native phones, a shared
Rust core) and, on the phones, of Signal and Element X.

## Why, in the code's terms

1. **NSH runs the app's logic on its UI engine, which exists only with a window.** Calls
   can't be answered on a locked iPhone (D-0189). There are 35 wrapper sites in `backend/` to
   escape screen-owned tasks, and the screen-share bug of D-0189 came from the same cause.
2. **The platform features NSH lacks were already native code** written around it: CallKit and
   PushKit, ReplayKit, the camera, the Android Gradle host, the share sheet. In a native app
   they're ordinary code in the platform's own language, with its documentation and tools.
3. **NSH's look-and-feel gaps** (no Material ripple, no Mica or Adwaita, app-drawn headers;
   `apps/ui/DESKTOP_GAPS.md`) disappear on the phones. On desktop, GPUI draws its own UI like
   NSH did, but Zed and Discord ship it at scale.

## What carries over

- **Unchanged:** app-core (the store, the `Messenger`, MLS, the ratchets, the calls key
  schedule), `songbird_client` (delivery), `songbird-calls-media` (LiveKit with per-sender
  E2EE), the content, sync, backup and token crates, and every server service. None of these
  depend on NSH.
- **Moved into the core:** the logic in `apps/ui/src/backend` (17,000 lines) and the
  application state in `apps/ui/src/store` (7,000 lines), rewritten without NSH primitives:
  - signals become observable state;
  - `Storage` becomes the core's store;
  - `fetch` becomes the core's own HTTP client;
  - `spawn` and timers become tokio.

  The UI-side logic that can be shared also moves (filters, sorting, search, formatting,
  notification rules), so it isn't written three times.
- **Rewritten per platform:** the screens (`apps/ui/src/features` and `ui`, 48,000 lines). The
  spec is the A0–A15 app prompts the NSH app was built from, with the NSH app as the behaviour
  reference.
- **Moved to the platform's language on the phones:**
  - the Rust platform code in `apps/device` and `apps/camera` (objc2, JNI) becomes Swift and
    Kotlin there;
  - on desktop it stays Rust, under GPUI;
  - the existing iOS targets (`NotificationService`, `ScreenShare`, `NotifyRules`) join the
    Xcode project as they are;
  - `apps/android` becomes the Compose app.

## Architecture

### The core (`crates/session`, exposed as `songbird-ffi`)

- **One process-wide core, started by the app at launch, with or without a screen.** On iOS,
  the app delegate starts it with PushKit and CallKit; on Android, the `Application` class and
  the services start it. A window is never needed.
- **The core owns:**
  - its tokio runtime;
  - the one `Messenger` (an actor thread, since `Net`'s futures aren't `Send`; `LOCK-plan.md`
    finding 7);
  - the store and the vault, with the vault key from the Keychain or Keystore through a small
    platform trait;
  - one HTTP client: hyper, rustls on aws-lc-rs, the proxy tunnel;
  - the delivery connection;
  - the call controller.
- **Its API is services and observable state**: `ChatList`, `Conversation`, `Call`,
  `Settings`, `Account`, …
  - each gives a snapshot plus a stream of changes, and takes commands;
  - the UIs keep no logic of their own beyond presentation;
  - **Swift** sees `AsyncSequence` / `@Observable` models built on the streams;
  - **Kotlin** sees `Flow`s;
  - **GPUI** sees the same Rust types directly.
- **The platform trait.** The core asks the platform for what only it can do: the vault key,
  notifications shown, the audio route, a file picked. Each app implements it once (BoltFFI
  callbacks on the phones, plain Rust on desktop).
- **Media frames** (call video, camera) cross as byte buffers into platform views:
  `CVPixelBuffer` on iOS, `SurfaceTexture` on Android, a GPUI texture on desktop. The
  existing native video work (D-0183) shows the shape.

### The design system, once

**Today's colour scheme is kept exactly (the owner's condition).** Today's `theme.json` stays
the one source of tokens: colours in every variant (light, dark, high contrast, and the themes
the person can pick), type, spacing, radii and motion. The values move unchanged.

A small generator writes them as Swift, Kotlin and Rust constants for the three UIs, so a
colour can't drift between platforms. A test compares every generated value with
`theme.json`, and screenshots of each platform are compared with today's app in light and dark
before a milestone's gate.

Each UI builds its own component set from the tokens, the platform's way.

**Design reviews.** Each screen is reviewed before its milestone's gate, with the resources the
owner gave (2026-12-05):
- Impeccable (`impeccable.style`): `distill`, `clarify` and `critique`;
- Anthropic's `frontend-design` skill (`skills.sh/anthropics/skills/frontend-design`): design
  review and critique;
- Impeccable's `quieter` (`skills.sh/pbakaus/impeccable/quieter`): making interfaces less noisy.

These guide the review of each platform's screens. They don't change today's colours, icons or
features.

### Calls on a locked phone

- **iOS** (as `LOCK-plan.md`, now in Swift):
  - a PushKit push reports a CallKit call;
  - the core connects and decrypts the offer, and the call is named;
  - the answer action joins the room and is fulfilled only once joined;
  - audio starts from `didActivateAudioSession`;
  - opening the app later shows the call in progress.
- **Android:**
  - the UnifiedPush message wakes the core in a short foreground service;
  - an offer becomes a `CallStyle` notification with Answer and Decline, handled by the core;
  - the call runs in a `phoneCall` foreground service under a self-managed `ConnectionService`;
  - nothing of the app shows over the lock screen.
- **The approved recommendations carry over** (D-0190): caller names on the lock screen with a
  setting to hide them, answering while app-locked with the app staying locked, and calls in
  Recents off.

## Gates inside the plan

- **BoltFFI, by benchmark** (constitution: "pick every library by benchmark"). The core's real
  API shapes are bound with BoltFFI and with UniFFI, the proven alternative Element X uses.
  The shapes are: async calls, streams of state, callbacks for the platform trait, and byte
  buffers for frames. The two are measured on a phone for call cost, stream throughput and
  binary size. BoltFFI is chosen unless it fails a shape or loses clearly; the numbers go to
  DECISIONS.md.
- **GPUI's accessibility, before any desktop screen is built.** Screen readers are a
  requirement. A chat list and a conversation built in GPUI must work with VoiceOver (macOS),
  NVDA (Windows) and Orca (Linux) through AccessKit. GPUI's forks describe AccessKit support,
  but one notes Zed sets no accessibility on its own elements, and `gpui-component`'s work
  began in mid-2026. If it falls short, see question 3.

## Milestones

| | What | Ends with |
| --- | --- | --- |
| M0 | The trials: BoltFFI vs UniFFI (benchmark), GPUI's accessibility, the token generator, the repository layout, CI building Swift, Kotlin and GPUI | The two gate decisions recorded |
| M1 | The core: runtime, store, vault, HTTP, delivery, the `Messenger` actor, the platform trait, the FFI crate | Integration tests: two cores exchange messages and a call with no UI in the process |
| M2 | The core's services: account and onboarding, chats, conversation, groups, contacts, settings sync, media, notifications rules, calls, backups, plans, devices and linking | Each service tested headless against the test stack |
| M3 | iOS: the SwiftUI app, design system, then feature by feature in A0–A15 order, ticked against `PHX-features.md`. Push with the existing NotificationService; CallKit with lock-screen answering; the ScreenShare extension | Parity with the NSH app on iPhone, checked on the two phones |
| M4 | Android: the Compose app, in the same order. UnifiedPush; `CallStyle` and `ConnectionService`; CameraX; MediaProjection | Parity on an Android phone |
| M5 | Desktop: the GPUI app for macOS, Windows and Linux. Tray, menus, windows, shortcuts, notifications | Parity on the three desktops |
| M6 | NSH retired: `apps/ui` removed, the security review of the whole move, the threat-model rows, the gate | The owner's approval |

M3 starts once M2's services for onboarding, chats and conversation exist; the rest of M2
continues beside it. M4 and M5 can overlap M3 once the core's API is stable.

## Security and privacy

- **Nothing changes on the wire or in the store**: app-core, the protocol and the server stay
  as they are, so the move adds no new attack surface on the server side.
- **One core, one `Messenger` per process**: MLS state and ratchets have a single writer.
- **Keys**: the vault key stays in the Keychain (`AfterFirstUnlockThisDeviceOnly`) and the
  Android Keystore. The core receives it through the platform trait and keeps it only in
  memory, zeroized on drop.
- **TLS**: all API traffic moves to rustls on aws-lc-rs (the standing rule), including on iOS
  where NSH used NSURLSession.
- **The FFI boundary**: the bindings are generated, never hand-written. The core validates
  every input from the UI side as it does from the network. No secret crosses the boundary
  except where a screen must show it (the recovery key, safety numbers).
- **New third parties**: BoltFFI (a build-time generator plus a small runtime) and GPUI with
  its dependencies. Each gets a DECISIONS.md entry with its licence, audit status and why.
  Both go through `cargo deny` and `cargo audit` like everything else.

## Tests

- **The core**: headless integration tests against the local test stack (messages, groups,
  calls, settings sync, backups, linking), with no UI in the process. The core's own unit
  tests come over from app-core and the backend.
- **The bindings**: a Swift and a Kotlin test suite calling the core through the generated
  bindings (async, streams, callbacks, errors).
- **Each UI**: XCTest and XCUITest (iOS), Compose UI tests (Android), GPUI's test harness
  (desktop). The screen-reader checks are part of each milestone's gate.
- **On devices**: the VERIFY.md checklist, rerun per platform, with locked-phone calls done by
  the owner.

## Questions for the owner

1. **The NSH app during the move**: freeze it as it is, as the behaviour reference, with no
   further work (recommended), or keep fixing it until the native apps replace it.
2. **GPUI's source**: Zed's `gpui` from crates.io or Zed's repository, with longbridge's
   `gpui-component` for widgets (recommended, to evaluate in M0), or `gpui` alone with
   Songbird's own components.
3. **If GPUI's screen-reader support falls short** in M0: Songbird contributes the missing
   AccessKit wiring to GPUI or `gpui-component` (recommended), or the desktop moves to SwiftUI
   on the Mac plus Compose on Windows and Linux.
4. **Call media on the phones**: keep `songbird-calls-media` (LiveKit in Rust, one E2EE
   implementation, recommended), or LiveKit's Swift and Kotlin SDKs with the frame
   encryption re-implemented for each.
5. **Minimum OS versions**: iOS 17 (SwiftUI's Observation; recommended) and Android 8.0 / API
   26 (recommended), or something else.
6. **Order**: iOS first, then Android, then desktop (recommended: the phones are where NSH
   failed, and the two iPhones are on hand), or the phones in parallel.
7. **The A0–A15 spec**: the native apps follow it as written, with NSH-specific instructions
   read as their platform's equivalent (recommended), or a revised spec first.
