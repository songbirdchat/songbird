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
  other devices. The one picked rings softly (the ringtone at a third) with "Continue the call
  from {device}", Not now / Pick up; while it rings, the caller's line says "· Ringing {device}".
- **History.** One entry per call on each device, recording "Answered on {device}" or "Moved to
  {device}". The footnote that said history was "synced across your devices" now says it is kept
  on this device, which is what is true.

## Privacy

Only this account's devices learn a call is live. The note (`SyncMessage.CallLive`) is sealed
per device like any sync message, sent `SILENT` with `EXPIRES 60`, kept in memory only and
dropped 300 s after it was last heard. "Move to…" wakes *all* of the account's devices, so the
server can't tell which one was asked. Nothing joins without the device's own keys: a fresh join
ticket the server already allows, media keys from the call's own secret, group exporter or link
grant, and the device's signed hello. The old device leaves only on a `TAKEOVER` from a
participant whose hello proves it is this account's device. The server is unchanged and sees
nothing it didn't see before. No `THREAT_MODEL.md` row was needed.

## Verified

- **Core.** `crates/songbird-ffi/tests/call_switch.rs`, against the real stack: Ben calls Ana;
  the phone answers and the desktop shows "Answered on Ana's iPhone". The desktop is offered the
  call and switches; the phone ends "Moved to Ana's MacBook". Audio flows both ways with the new
  identity, and the verification code is unchanged. The call moves back to the phone with Move
  to…. Ben's call never ends and he never sees Ana twice. One history entry per device.
- **The desktop, driven for real** with the dev driver (`apps/desktop/src/dev.rs`). The setup:
  two linked desktops ("Ana's MacBook", "Ana's ThinkPad"), a test peer as Ana's phone
  (`PEER_DEVICE="Ana's iPhone"`) and a second as Ben, on a backend of its own. Steps:
  1. Ben calls; the phone picks up.
  2. Both desktops say "Answered on Ana's iPhone" and show the bar ([1](call-handoff/1-bar-switch-here.png)).
  3. MacBook: Switch here. The call goes on at 0:14 ([2](call-handoff/2-carried-on-desktop.png)) and the phone ends "Moved to Ana's MacBook".
  4. MacBook: More → Move to… ([3](call-handoff/3-move-to.png)). The ThinkPad rings softly ([4](call-handoff/4-continue-the-call.png)), and its tray offers "Switch call here from Ana's MacBook".
  5. ThinkPad: Pick up. The MacBook ends "Moved to Ana's ThinkPad".
  6. The phone (`switch`) takes it back; the ThinkPad ends "Moved to Ana's iPhone".

  Ben's call never ended and he always saw one participant. History on each desktop: one entry
  per call ([5](call-handoff/5-history.png)).
- **iOS** builds for the simulator (`scripts/build-core.sh ios dev`, then `xcodebuild … -sdk
  iphonesimulator`: BUILD SUCCEEDED). It has the same bar, card, Move to… and wording; the
  carried call goes through CallKit as a call this phone starts, and a moved call ends there as
  answered elsewhere. Not run on a phone.
- **Android** builds (`scripts/build-core.sh android`, then `gradle assembleDebug`: BUILD
  SUCCESSFUL). It has the same bar, card, Move to… and wording. Telecom ends a moved call as
  answered elsewhere, and the device name comes from Settings' device name. Not run on a
  phone. With the app in the background, the soft ring plays but no notification shows the
  card.
- **Tests:** songbird-session (130), songbird-app-core, songbird-content (vectors included) and
  the desktop's call tests pass. `call_switch` and `two_cores` pass against the stack. Clippy is
  clean on content, app-core, session and songbird-ffi; the desktop's only warnings are older
  ones. The `call_message` fuzz target ran 2.6 M runs with no finding.
- **The same wording in chats:** a call card in a conversation said "Declined" for a call answered
  on another device. On all three apps it now says "Answered on {device}" / "Moved to {device}".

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

- **`CallHistorySync` is not built.** Each device keeps its own history, now with the
  answered/moved wording. One history across devices is a feature of its own.
- **Which devices are online isn't known.** There is no own-device presence, so Move to… lists
  every linked device.
- **Unnamed devices.** A device is listed under its label ("Linked device 9e9643") until it has
  sent a call note with its name, or the person names it in Linked devices. Sending each
  device's name to the others when it links would close this.
- **Group calls.** Members drop a switching device's twin once its hello verifies, but they may
  see its tile for a moment before.
- **Linux and Windows desktops** were not built here (macOS only). The shared path has no macOS
  API: the name comes from `/etc/machine-info` or the hostname on Linux and `COMPUTERNAME` on
  Windows, and the tray item uses `tray-icon`'s menu on Windows.
- **Server timing:** a device linked moments ago is listed as pending until the delivery
  service's next directory reload, so own-device sends to it right after linking get a 409
  (seen in the test; the test waits it out).
