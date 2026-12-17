# GAP-4 — the iPhone's notification extension opens the message itself (D-0341)

Branch `ios-notify-decrypt`, on top of `native-owner-fixes` (PR #99, D-0340's queued receipts).
Nothing pushed; the owner decides.

## What changed

- **Core** (`crates/session`): `storelock.rs` (the cross-process `flock`), `Config::headless`,
  `Core::stop(&self)` that waits for the store to close and the lock to go, `pass.rs` (the
  headless pass), `Delivery::close_cleanly` and `activity`. A headless core connects, sends the
  receipts queued earlier, takes what waits, decides notices with `notify.rs`, sends the receipts
  for what came, closes cleanly and stops. It starts no presence, sync, publishing, jobs, profile
  fetches, downloads, outbox or key refill, and keeps a scene set for both for the app
  (`Messenger::defer_scene`, app-core).
- **FFI** (`crates/songbird-ffi`): `pass::NotificationPass` (`run`, `cut`), `SongbirdCore::stop`
  that closes the store even while commands still hold the core.
- **iOS** (`apps/ios-native`): the store moves into the app group (`AppModel.dataDir`); the
  vault key is in the app's Keychain access group, which the extension lists
  (`KeychainVault(creates:)`); the app stops its core 2 s after going to the background
  (`park`) unless a call, live location, ring or backup holds it (`hold`/`letGo`), and starts it
  again on return, telling a running pass to finish (`StoreTurns`); the extension
  (`NotificationService/NotificationService.swift`) runs the pass and draws communication
  notifications; read chats take their notices back (`Notices.clearRead`).

## Tests

| Test | Where | What it shows |
| --- | --- | --- |
| `a_second_taker_waits_until_the_first_lets_go`, `a_patient_taker_gives_up_as_busy_and_a_waiting_one_gets_it` | `crates/session/src/storelock.rs` | the lock, its patience |
| `the_lock_holds_across_processes_until_the_holder_dies` | same | a child process's lock keeps this one off; SIGKILLed, it lets go |
| `a_headless_core_makes_nothing_where_the_app_kept_no_vault` | `crates/session/src/core.rs` | no folder, lock file or vault made; the key isn't asked for |
| `a_headless_core_yields_while_the_app_has_the_store_and_gets_it_once_stopped`, `the_app_waits_for_a_pass_to_let_go` | same | the two take turns |
| `one_notice_per_chat_…`, `at_most_the_newest_sixteen_chats` | `crates/session/src/pass.rs` | what a pass hands back |
| `deferred_scenes_round_trip_and_a_damaged_tail_is_dropped` | `crates/app-core/src/messenger.rs` | the scenes kept for the app |
| `a_pass_shows_who_wrote_and_what_and_the_sender_sees_delivered` | `crates/songbird-ffi/tests/notification_pass.rs` (compose stack) | busy while the app runs; a pass names the sender and text; the sender sees Delivered; hidden content names no one; the app then has each message once and nothing comes again |

All but the last pass (`cargo test -p songbird-session -p songbird-app-core --lib`: 161 and 76;
clippy pedantic and fmt clean, songbird-ffi included). The last compiles but hasn't run green
yet: on 2026-12-17 the shared compose Iggy was saturated by other sessions' stack runs (sends
answered 503, "iggy error 58"), and the untouched `receipts` stack test failed the same way. Run
it on a quiet stack before merging:

```
cd crates/songbird-ffi && cargo test --test notification_pass
```

The iOS app with both extensions builds for the simulator and for devices (Debug, unsigned:
signing needs the owner's profiles).

## What only the owner's phone can verify

APNs needs a signed build on a device, and the extension's limits (time, memory) are the
device's. Two iPhones, A (sender) and B (receiver), a development or TestFlight build with the
App Group, the Keychain group and the communication-notifications capability in its profiles:

1. **Put away, unlocked.** B opens Songbird, then goes to the Home Screen. After 3 s, A writes.
   B shows A's name, the text and A's photo; A sees Delivered within a few seconds, B never
   opening Songbird.
2. **Locked.** The same with B locked (after its first unlock since boot), and with B's Songbird
   force-quit from the app switcher.
3. **A group.** A writes in a group with B: the notice shows the group's name and photo with A's
   on its corner.
4. **Hidden.** B turns on Settings › Notifications › Hide notification content: the notice says
   only "Songbird / New message", no photo. Same with the app lock on, and for a locked chat.
5. **Muted.** A muted chat's message shows nothing that rings (a quiet notice may stay until
   Apple's filtering entitlement).
6. **Several.** A writes five messages quickly: they all show, oldest first, only the newest
   ringing; opening the chat takes them away. Reading the chat on B's desktop takes them away
   once B's phone app next runs.
7. **Coming back mid-pass.** A writes, and B opens Songbird at once: the app opens normally
   (a moment's "connecting"), the message shows once, and nothing is lost or doubled.
8. **No crash on backgrounding.** In a Release build, put B away and back twenty times over a
   few minutes, with messages coming: no `0xdead10cc` crash (Settings › Privacy › Analytics ›
   Analytics Data, `Songbird-…` reports) and no `SongbirdNotify` jetsam report.
9. **Calls still ring.** With B put away, A calls B: CallKit rings (PushKit), the call connects;
   after hanging up and putting B away, the next message still shows its sender.
10. **Backup away.** With a backup due and B charging on Wi-Fi overnight, the backup runs (its
    date in Settings › Backups) and messages afterwards still show their senders.
11. **Upgrade.** Installing this build over the previous one keeps B's account and chats (the
    store moved into the app group once).
12. **Memory and time.** In Console.app on the Mac, filter `songbird-nse pass`: each line's time
    stays well under 20 000 ms, `released true`, and the footprint under about 20 MB.

## Open risks

- A call offer a pass takes shows as an "Incoming call" notice, not CallKit's ring.
- A push the pass finds nothing for can't be dropped without Apple's filtering entitlement.
- If iOS ends the extension at its deadline mid-pass, it is killed holding the lock (the lock
  goes with it); what it stored stays, and what it didn't acknowledge comes again, stored once.
