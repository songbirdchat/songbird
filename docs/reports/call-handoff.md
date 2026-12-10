# Switching a live call to another device (D-0319)

Branch `native-call-handoff` (from `native-retire-nsh`). Not pushed, no PR: waiting for the owner.

## What works now

A call answered on one of this account's devices can be carried on from any other: iPhone,
Android, and the desktop on macOS, Linux and Windows, in any direction. The other person hears no
gap and sees one tile throughout.

- **Answered on {device}.** A call answered on another device ends here as "Answered on Radu's
  MacBook" (it used to say "Answered on another device", and "Answered on your phone" on iOS).
  The ringing card stays long enough to show it.
- **The bar.** While a call goes on elsewhere: "On a call with Mara on Radu's iPhone · Switch
  here". On the desktop it is also in the menu-bar/tray menu ("Switch call here from Radu's
  iPhone", macOS and Windows; Linux has no tray) and in the ⌘K palette.
- **Switch here.** This device joins with its own keys; the old one leaves by itself and says
  "Moved to {this device}". The new device shows "Moved here from …" and keeps the call's clock.
- **Move to…** (the call's More, and "Move call to another device" in ⌘K): lists this account's
  other devices, each by its own name. The one picked rings softly (the ringtone at a third) with
  "Continue the call from {device}", Not now / Pick up, while Songbird is open or running there;
  meanwhile the caller's line says "· Ringing {device}". On Android, with Songbird away, the ask
  is a notification (below).
- **Device names everywhere.** Each device tells the others its own name (the Mac's Computer
  Name, the Linux pretty hostname, the Windows computer name, the Android device name, the
  iPhone's name) as it starts and whenever a device is linked. Move to…, Linked devices and the
  history name every device before it has been in a call; a label you gave a device still wins.
- **One call history across your devices (`CallHistorySync`).** The device that held a call to
  its end sends it to the others; their "Answered on …" (or their share of a moved call) becomes
  that entry, with the whole call's length: "Ana's iPhone · 21:41 · 45 sec" beside the incoming
  arrow ([5](call-handoff/5-history.png)), "Incoming on Ana's iPhone" on the call's page and to
  screen readers. Missed, declined and failed calls are the account's, wherever they rang.
  Deleting calls or clearing the history does the same on every device, and a late copy never
  brings a deleted call back. Calls from before a device was linked don't reach it, as messages
  don't. The footnote says the history is end-to-end encrypted and synced across your devices,
  which is now true.
- **Groups and call links.** When someone's device carries a group or link call on, the others
  see their tile stay put: a newcomer waits for its hello (at most 3 s) and is swapped in place,
  so nobody flickers in twice or shows as an unknown tile. A newcomer whose hello doesn't come is
  shown as it is, unverified: nobody is ever in a call unseen.
- **Android, Songbird in the background.** A call asked to move here is a notification on its
  own channel ("Calls from your other devices"): "Continue the call from Radu's MacBook", With
  Mara, Not now / Pick up, gone after 30 s. It is silent (the soft ring is Songbird's own). The
  lock screen shows the device only, never who the call is with, and Pick up moves the call only
  once the phone and Songbird's app lock are open, so whoever holds a locked phone can't pull your
  call onto it.

## Privacy

Only this account's devices learn a call is live. The note (`SyncMessage.CallLive`) is sealed
per device like any sync message, sent `SILENT` with `EXPIRES 60`, kept in memory only and
dropped 300 s after it was last heard. A "Move to…" ask is the same note, to every device, so the
server can't tell an ask from the rest, nor which device was picked. It wakes nobody, by choice:
an iPhone's notification extension can't read what a push is for and shows every wake-up as
"New message", so waking all devices would put a false alert on every iPhone and iPad of the
account, and waking only the one picked would tell the server which. The history sync and device
names are sealed, silent own-device sends too. Nothing joins without the device's own keys: a fresh join
ticket the server already allows, media keys from the call's own secret, group exporter or link
grant, and the device's signed hello. The old device leaves only on a `TAKEOVER` from a
participant whose hello proves it is this account's device. The server is unchanged and sees
nothing it didn't see before. No `THREAT_MODEL.md` row was needed.

## Verified

- **Core.** `crates/songbird-ffi/tests/call_switch.rs`, against the real stack: the desktop
  knows the phone by name before any call. Ben calls Ana; the phone answers and the desktop shows
  "Answered on Ana's iPhone". The desktop is offered the call and switches; the phone ends "Moved
  to Ana's MacBook". Audio flows both ways with the new identity, and the verification code is
  unchanged. The call moves back to the phone with Move to…. Ben's call never ends and he never
  sees Ana twice. After it, the desktop's entry becomes the phone's (its whole length, on Ana's
  iPhone), and deleting it on the phone deletes it on the desktop. A second test moves a call
  link's call from the phone to the desktop: Ben never sees Ana twice nor an unidentified tile
  (with the hold-back switched off, this test fails).
- **The desktop, driven for real** with the dev driver (`apps/desktop/src/dev.rs`). The setup:
  two linked desktops ("Ana's MacBook", "Ana's ThinkPad"), a test peer as Ana's phone
  (`PEER_DEVICE="Ana's iPhone"`) and a second as Ben, on a backend of its own. Steps:
  0. Before any call, the phone lists "Ana's MacBook, Ana's ThinkPad" by name.
  1. Ben calls; the phone picks up.
  2. Both desktops say "Answered on Ana's iPhone" and show the bar ([1](call-handoff/1-bar-switch-here.png)).
  3. MacBook: Switch here. The call goes on at 0:14 ([2](call-handoff/2-carried-on-desktop.png)) and the phone ends "Moved to Ana's MacBook".
  4. MacBook: More → Move to… lists "Ana's iPhone" and "Ana's ThinkPad" ([3](call-handoff/3-move-to.png)). The ThinkPad rings softly ([4](call-handoff/4-continue-the-call.png)), and its tray offers "Switch call here from Ana's MacBook".
  5. ThinkPad: Pick up. The MacBook ends "Moved to Ana's ThinkPad".
  6. The phone (`switch`) takes it back; the ThinkPad ends "Moved to Ana's iPhone".

  Ben's call never ended and he always saw one participant. History on each desktop: one entry
  per call, synced: the MacBook shows the call as the phone held it, "Ana's iPhone · 45 sec"
  ([5](call-handoff/5-history.png)).
- **iOS** builds for the simulator (`scripts/build-core.sh ios dev`, then `xcodebuild … -sdk
  iphonesimulator`: BUILD SUCCEEDED). It has the same bar, card, Move to… and wording; the
  carried call goes through CallKit as a call this phone starts, and a moved call ends there as
  answered elsewhere. Not run on a phone.
- **Android** builds (`scripts/build-core.sh android`, then `gradle assembleDebug`: BUILD
  SUCCESSFUL). It has the same bar, card, Move to… and wording. Telecom ends a moved call as
  answered elsewhere, and the device name comes from Settings' device name. With Songbird away,
  the ask is a notification (above). Not run on a phone.
- **Tests:** songbird-session (131), songbird-app-core, songbird-content (vectors, and the
  independent `tools/content-vectors` check against content.proto) and the desktop's 117 pass.
  `call_switch` (both tests), `call_links` and `two_cores` pass against the stack. Clippy is clean
  on content, app-core, session and songbird-ffi; the desktop's only warnings are older ones. The
  `call_message` fuzz target ran 2.6 M runs and `content` (seeded with the new messages) 3.9 M,
  with no finding.
- **The same wording in chats:** a call card in a conversation said "Declined" for a call answered
  on another device. On all three apps it now says "Answered on {device}" / "On {device} · 5 min".

## Found and fixed on the way

- Calling someone who had just linked a device failed: a device mismatch on the call signal
  wasn't retried. It now refetches and retries once.
- The first drive with three devices showed that "Move to…" sent the note to the asked device
  alone. The server refuses an own-device send that leaves devices out (409); the two-device test
  couldn't catch that. The note now goes to every device (which also hides the choice from the
  server), and the drive passed.
- The desktop's call screen ignored a second end of the same call (answered elsewhere, then
  carried on here and moved away). A call that goes live again now shows its next end.

## Left, and why

- **An iPhone asleep isn't asked.** "Move to…" reaches a device while Songbird is open or
  running there (desktops always), or the moment it connects within the minute; the sheet says
  so. Waking a sleeping iPhone honestly needs its notification extension to open the push itself
  (decrypt it with the core) and show only what it is, which is a feature of its own; it would
  also give message notifications their sender and text.
- **Which devices are online isn't known.** There is no own-device presence, so Move to… lists
  every linked device.
- **Linux and Windows desktops** were not built here (macOS only). The shared path has no macOS
  API: the name comes from `/etc/machine-info` or the hostname on Linux and `COMPUTERNAME` on
  Windows, and the tray item uses `tray-icon`'s menu on Windows.
- **Not on a phone yet.** The iOS and Android builds weren't run on a device, so the Android
  notification and lock-screen version are checked by reading, not seen.
- **Server timing:** a device linked moments ago is listed as pending until the delivery
  service's next directory reload, so own-device sends to it right after linking get a 409; the
  device name is retried at 10 s, 60 s and 5 min for this.
