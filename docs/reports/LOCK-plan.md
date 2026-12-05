# LOCK — Answering calls from the lock screen: plan, milestones and the owner's questions

- Date: 2026-12-05
- Asked for by: the owner, after the phone tests of D-0189 ("i think we need native platform
  code for answering from lockscreen").
- Status: **approved by the owner on 2026-12-05 ("Approve all"), then superseded the same day
  by `PHX-plan.md` (D-0190)**: Songbird leaves NSH. This plan's engine-free core becomes PHX's
  M1, and its lock-screen answering moves into the native apps. Kept for its analysis of what
  in the NSH app needs the engine.
- Base: `verify-checklist` at `beb237e` (D-0189).
- Way of working (as earlier plans): one branch and one PR. Each milestone gets a commit,
  tests, a report `docs/reports/LOCK-Mn.md` and a decision record. An independent security
  review of the whole diff comes before the gate, and nothing is merged without the owner.
- Read for this plan:
  - the app's backend (`apps/ui/src/backend/{mod,chat,ws,calls,callkit,vault}.rs`), app-core's
    `Messenger` and `Net`, `songbird_client`, `songbird_calls_media` and `apps/device`;
  - the Android host (`apps/android`);
  - the NSH 0.7.0 sources, with paths given below. Every claim about NSH comes from those
    sources.

## Summary

Today a call answered on a locked iPhone never connects:
- CallKit hands the answer to an app that has no window.
- NSH starts its engine only with a window, and nearly all the app's backend glue needs the
  engine.
- The system screen says "connected" while nobody joined.

On Android the problem comes earlier. A push can't say whether it is a call or a message
(PROTOCOL §9, D-0176), so a locked phone shows only "You may have new messages or a call."

**The plan: an engine-free core that the UI becomes a client of.** The core is a new crate,
`apps/session`. It owns:
- its own tokio runtime;
- the one `Messenger` in the process;
- the delivery connection;
- the HTTP client;
- the call controller.

It starts when the app process starts, with or without a window. CallKit (iOS) and a
foreground service (Android) drive it with no UI at all. When the window comes (the person
unlocks and opens Songbird), the NSH engine starts, the UI attaches to the running core, and it
shows the call already in progress.

This is how Signal is built: the call and the message pipeline never depend on a screen being
on.

## Findings that shape the plan

1. **NSH 0.7 starts its engine only from a laid-out window.** The path is
   `SceneDelegate::will_connect`, then `AppView::layoutSubviews` once the bounds are non-zero,
   then `Engine::start_with` (`nsh-platform-ios-0.7.0/src/app.rs:134,258`,
   `src/surface.rs:180-207,884,954`). `run_app` takes no headless option.

   `nsh_engine::Engine::start_with` could be driven by hand with a no-op sink, but the iOS
   network it would need (`net::network()`) is crate-private, and a second engine would then
   race the real one. Changing NSH is ruled out (the standing rule).
2. **Almost all the app's backend glue panics without the engine.** Signals, `global`,
   `Storage`, `data_dir`, `try_store`, `spawn`, `set_timeout` and `fetch` all assert that an
   engine is running (`nsh-core-0.7.0/src/element/reactive.rs:124,163`,
   `src/element/ambient.rs:318`).
3. **Most of what a call needs is already engine-free:**
   - app-core: the encrypted store, the `Messenger`, decryption, `answer_call`, the ticket,
     `call_hello`, the key schedule;
   - `songbird_client`: the delivery WebSocket, on rustls with aws-lc-rs;
   - `songbird_calls_media`, given a tokio runtime;
   - `apps/device`: the Keychain vault key, PushKit and CallKit, the audio session;
   - the request signing and the vault's AES-GCM.

   app-core takes its transport through one trait, `messenger::Net` (`messenger.rs:62-91`),
   which is the seam. The app implements it as `AppNet` (`chat.rs:851`) on top of NSH's
   `fetch`.
4. **The keys can be read on a locked phone.** The vault key is a Keychain item with
   `AccessibleAfterFirstUnlockThisDeviceOnly` (`apps/device/src/apple.rs:56`), the same class
   Signal uses. Before the first unlock after a reboot, nothing can be read, and a call can't be
   answered (see "Security").
5. **The key-value store can be shared.**
   - The app's settings and secrets live in `<data_dir>/storage.json`, through NSH's storage.
   - `nsh_engine::FileStorage::open(dir)` is public and returns the one instance per path in
     the process (`nsh-engine-0.7.0/src/storage.rs:30-57`).
   - So the core and a later engine read and write the same store without racing.
   - The database (`songbird-core.db`, SQLCipher) has no explicit file-protection class today,
     so it gets iOS's default (readable after first unlock).
6. **The UI fills today's "is this chat ours" check.** `chat::owns` reads a thread-local map
   that only the UI fills. With no UI, every offer would be dropped silently
   (`calls.rs:426`). The core must answer it from the store.
7. **A process may hold only one `Messenger`.** Two (a headless one plus the UI's) on the same
   database would both write MLS state and ratchets: that is how group state forks. So the core
   owns the only one, and the UI's `chat::core()` becomes a handle to it, never a second open.
8. **Android loads the Rust library only from NSH's activity** (`Startup.java:75`), and its
   push service only posts a notification. The library must load from a service too.

## Design

### The core (`apps/session`)

The core holds no UI code and no NSH dependency. It owns:

- **A runtime.** A multi-thread tokio runtime of the app's own, started once per process.
  Started from `ApplicationEvent::Launched` on iOS (where `callkit::start` already runs) and
  from the Android services and the activity.
- **The store.**
  - `FileStorage::open(data_dir)` for the key-value store, plus the vault's crypto, moved out
    of `backend::vault`.
  - `data_dir` is computed exactly as NSH does: `Application Support/nsh/<app dir>` on iOS,
    the app's files directory on Android.
  - The endpoint, account and device become a plain struct, not a signal.
- **HTTP: one transport, the app's own.** It uses hyper with `songbird_client::web_tls()`
  (rustls on aws-lc-rs) and the existing proxy tunnel (`songbird_client::https::Tunnel`).
  Deadlines use `tokio::time::timeout`.

  It replaces NSH's `fetch` for **all** of the app's API traffic, not only headless calls:
  - one code path to review, instead of two that drift;
  - aws-lc-rs everywhere (NSH's `fetch` is NSURLSession on Apple);
  - nothing can reach a system cache (D-0188 had to turn `URLCache` off by hand).
- **Delivery.** The `songbird_client::Client` and its reader loop move out of `ws.rs`, as
  tokio tasks.
- **The `Messenger` actor.** One thread with a current-thread runtime and a `LocalSet`, since
  `Net`'s futures aren't `Send`, owns the `Messenger`. Callers send it jobs:
  `with_core(|m| async { … })`. The UI's `core()` lock becomes this.
- **The call controller**, split from `backend::calls`:
  - the call state (`Live`), the keys, the app-core call steps, the calls-media room, and the
    hello and verification;
  - policy checks from the store: unknown callers blocked, busy, the chat known;
  - it emits `CallEvent`s and takes commands (answer, end, mute, video, share).
  - The UI's `backend::calls` becomes the presentation: it maps `CallEvent`s to `ui::live`, and
    presses to commands.
- **Inbound events.** Received messages, receipts and calls go out on a channel. When the
  engine runs, the UI drains it on the engine thread (what `ws.rs` and `chat::receive` do
  now). With no UI, only calls and what a call needs are handled; messages stay in the store
  for the UI to show later, as now.

### iOS: answering with no window

**What happens:**
1. A VoIP push arrives. iOS launches or wakes the app, and PushKit reports a call from
   "Songbird" at once, as now (required).
2. The core connects, if it isn't connected, and fetches. The offer arrives and decrypts.
3. The controller checks the policy and binds the offer to the CallKit call. It names it
   through `reportCallWithUUID:updated:` from the store's contact names, not the UI's.
4. **The person answers on the lock screen** (`CXAnswerCallAction`):
   - The action is **not fulfilled at once**, as it is today. The controller answers (the
     ticket, the answer signals) and joins the room.
   - `fulfill()` is called once the room is joined. On failure or a 20 s deadline,
     `fail()` is called, and iOS shows the call failed instead of a false "connected".
5. **Audio** starts only from `provider:didActivateAudioSession:`, as now, through WebRTC's
   manual audio. That's what Apple requires for audio from the background.
6. **End, mute and the hold timeout** act on the controller with no UI. The other side
   hanging up ends the CallKit call.
7. **Later, the person unlocks and opens Songbird.** The engine starts, the UI attaches, reads
   the controller's current call, and shows it connected. Video and screen sharing become
   available from there. A locked phone carries audio only, as on every phone.

**Info.plist:** `UIBackgroundModes` already has `voip` and `audio` (D-0176).

**File protection:** `songbird-core.db`, its WAL and `storage.json` get an explicit
`NSFileProtectionCompleteUntilFirstUserAuthentication`, so a later default or migration can't
silently make them unreadable on a locked phone, or readable before first unlock.

### Android: ringing and answering on a locked phone

1. **The push wakes the core.** `SongbirdPushService.onMessage` (when not in front):
   - loads the Rust library and starts a short foreground service (`shortService`, Android
     14+; `dataSync` before);
   - the core connects and fetches.

   What happens next depends on what arrived:
   - An offer: step 2.
   - Messages only: one notification, as now. Real message notifications could come from here
     later; they're out of scope for this plan.
2. **The ring.** A `Notification.CallStyle.forIncomingCall` notification, with answer and
   decline actions and the ringtone, on the lock screen. **Answer** and **Decline** go
   straight to the core over JNI. No activity opens, so nothing of the app shows over the lock
   screen.
3. **The call.** The call runs in a foreground service of type `phoneCall`, registered as a
   **self-managed `ConnectionService`**. That gives the system's audio routing (Bluetooth,
   car, wired) and the call priority Android 14 requires for that service type, as Signal
   does. The ongoing `CallStyle` notification has hang-up and mute.
4. **Opening the app** (tapping the notification after unlocking) attaches the UI to the
   running call, as on iOS.

### When the UI starts during a call

The UI never opens a second `Messenger` or joins a second room. At startup it asks the core for
its state:
- the account;
- the connection;
- the current call, if any.

It then builds `ActiveCall` from that state. Native video views attach to the controller's
tracks, as now.

## Security and privacy

- **Before first unlock** (after a reboot), the Keychain item and the protected files can't be
  read. iOS doesn't deliver VoIP pushes to an app whose data is locked this way, and the core
  checks too: if the vault can't be read, it ends the CallKit call as failed at once and keeps
  nothing.
- **The lock screen shows only what CallKit or `CallStyle` shows:** the caller's name, or
  "Songbird" (question 3). No chat content, avatar or message is ever drawn while locked:
  nothing of the app's UI shows, by design.
- **App lock** (Face ID or PIN, D-0172): answering a call doesn't unlock the app. The call
  runs; opening Songbird still asks for Face ID before any chat shows, and the call screen
  over the lock gives only the call controls (question 4).
- **Calls in Recents stay off** (`includesCallsInRecents = false`, D-0176), so the system call
  log holds nothing.
- **One `Messenger` per process** (finding 7) protects the MLS state and ratchets from two
  writers.
- **No new third party.** CallKit, PushKit, `ConnectionService` and `CallStyle` are the
  system's. The HTTP change removes Apple's TLS stack from the API path rather than adding
  anything.
- **The threat model** gains a row:
  - Who: someone holding a locked phone.
  - What they get: an incoming call's caller name (per question 3), and they can answer.
  - What they don't get: anything from the store.

## Tests

- **The core with no engine, on macOS:** two cores, two accounts on the local test stack.
  One calls, the other answers through the controller, with no NSH anywhere in the process.
  The test checks the hello verification, the media connection and the hang-up. This is the
  proof that nothing engine-bound is left on the path.
- **Policy without UI:** unknown caller blocked, busy, chat unknown, offer expired.
- **The UI attaching to a running call:** a headless NSH test (`nsh_testing::Headless`)
  starting while the controller has a call; the call screen shows it connected.
- **HTTP:** the new transport against the test stack, the proxy tunnel, deadlines, and no
  caching (no cache exists to check).
- **On the phones (the owner must lock them; vmpal can't):**
  - iPhone locked: the call rings, is answered, both sides hear each other. Then unlock, open
    Songbird, and the call is shown connected.
  - iPhone before first unlock: the call shows failed.
  - Android locked: the `CallStyle` ring, answer, audio, Bluetooth.

## Milestones

| | What | Ends with |
| --- | --- | --- |
| M1 | `apps/session`: the runtime, the store, the vault, the HTTP transport. `AppNet` moves onto it; the UI keeps working on the new transport. | The app behaves as before; HTTP tests |
| M2 | The `Messenger` actor and delivery in the core; the UI's `core()` and `ws.rs` become handles. | The app behaves as before; one `Messenger` per process |
| M3 | The call controller split out; `backend::calls` becomes presentation. | The engine-free two-core call test |
| M4 | iOS: CallKit drives the controller with no window; deferred `fulfill`; file protection; the UI attaching mid-call. | A locked iPhone answers (owner's check) |
| M5 | Android: the push wakes the core, `CallStyle` ring, self-managed `ConnectionService`, `phoneCall` service. | A locked Android phone answers |
| M6 | The security review of the whole diff, the threat-model row, the gate. | The owner's approval |

M1 and M2 are the large ones. They touch every backend file but change no behaviour, and each
ends with the app working as before, checked on the phones.

## Questions for the owner

1. **The architecture**: the engine-free core owning the one `Messenger`, with the UI as its
   client (recommended), versus starting an NSH engine by hand with no window (rejected: it
   uses NSH internals, and a second engine would race the real one), versus a change in NSH
   (ruled out by the standing rule).
2. **HTTP**: move all of the app's API traffic to the core's own hyper and rustls client
   (recommended: one path, aws-lc-rs only, works with no engine), or keep NSH's `fetch` for
   the UI and add a second client only for headless calls (two transports to keep alike).
3. **The caller's name on the lock screen**: shown, as Signal and WhatsApp do (recommended,
   with a setting "Show caller names on the lock screen" that turns it into "Songbird"), or
   always "Songbird".
4. **App lock and calls**: a call may be answered while the app is locked, and the app stays
   locked (recommended), or app lock refuses calls until unlocked.
5. **Android over the lock screen**: answer from the `CallStyle` notification, with no app
   screen over the lock (recommended: nothing of the app shows while locked), or a full-screen
   call screen over the lock (needs the activity shown over the keyguard, toggled at run time,
   and limits what that screen may show).
6. **When**: Prompt 8's push host work was deferred until the whole app is built. This plan is
   part of it. Start now, or keep it with the rest of push.
