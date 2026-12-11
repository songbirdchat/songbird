# Desktop audit — the GPUI app against WhatsApp Desktop (D-0324)

Date: 2026-12-11. App: `apps/desktop` on the Rust core, at `origin/main` 67bd4089 plus this
branch. Compared with WhatsApp Desktop for macOS (the native one, 2026) and with our iOS app
(`apps/ios-native`), which is the reference for behaviour. Location (maps, live location,
request-location) is out of scope: another session owns it.

## How it was checked

- **Live**: a dev backend (`scripts/dev-app-backend.sh --lan`), two scripted peers
  (`examples/test_peer.rs`: "Ana's iPhone", the account's phone, and Ben, a friend), and the
  desktop linked to Ana's account, driven with `scripts/dev-drive.sh` and checked by screenshot.
- **Code**: two read-through audits (shell, chat list, notifications, tray, shortcuts, windows;
  and the conversation, rich bodies, composer, calls), every finding then checked by hand before
  it went on the list. One finding didn't survive (Unblock on a linked device: it works, the
  block list is the server's).
- **Android vs iOS**: a read-only comparison of `apps/android` against `apps/ios-native`,
  location left out. Listed at the end as follow-ups; nothing on Android was changed here.

Rating: **ahead** (better than WhatsApp Desktop), **par**, **behind** (works, rougher), **gap**
(missing or broken). "Now" is after this branch.

## Ratings

| Area | Before | Now | Notes |
|---|---|---|---|
| Onboarding and linking | behind | par | Linking by QR works. A new desktop started empty, and a message sent within ~1 s of linking never reached it. Fixed (D-0326): the phone sends its chats and messages, written after the linking window, as an E2E-encrypted one-fetch attachment; the list says "Bringing N messages from your phone…" meanwhile. |
| Chat list | par | par | Filters, lists, pin, archive, lock, mute all there. An album's preview says just "Photo". The list isn't virtualised (fine at hundreds of chats, not at thousands). "No chats yet" shows when every chat is archived. |
| Text, replies, reactions | par | par | Live: send, reply, react all right. |
| Edits | behind | par | Saving an edit threw the reader to the bottom. Fixed. |
| Deletes | par | par | |
| Photos and albums | gap | ahead | The desktop missed D-0317: albums of 2–3 drew as separate photos, and Copy/Forward/Star/Delete on an album acted on its first photo only. Fixed: grid from 2, layouts by count as on iOS, bare photos without a plate, actions on the whole album, the grid built from the messages around it (pop-outs and old history too). |
| Files | behind | par | Checked in code. A stalled download spun for up to ~36 h before Retry showed; now 45 s of silence fails it and Retry shows (D-0326). |
| Voice notes | par | par | A paused note kept a 15 Hz timer running: stopped now. |
| Stickers, GIFs, emoji | behind | par | The composer's Emoji button opened the Stickers tab. Fixed. |
| Read receipts | gap | ahead | Messages were marked read (receipts sent) while the window was behind another app, the list scrolled up, the app locked, or a page covered the chat; and opening a message request sent receipts. Now read only when someone can see it; a request's receipts wait until it is accepted and then go. WhatsApp marks read on window focus alone. |
| Typing | behind | par | The indicator dropped after 8 s and a long typist never re-said it. Now 15 s (PROTOCOL §5.7) and re-said every 10 s. |
| Disappearing messages | behind | par | Labels rounded any timer to 24 h / 7 d / 4 w, and the desktop offered 3 of iOS's 6 lengths. Now the same 6 choices, and any other length is said as it is. |
| Groups | behind | par | "Delete chat" on a group you're still in deleted it locally while you stayed a member, so it came back with the next message. Core now leaves first (all three apps). |
| Calls | par | ahead | Incoming card, answer, and moving the call to the phone (D-0319) worked live. The "On a call … Switch here" bar covered the chat header; it now sits in the title band. |
| Settings | par | par | "Settings couldn't sync: the server isn't reachable" showed when the server answered 503. Words now say what is known. |
| Notifications | behind | par | Fired for archived chats kept archived; delivered ones stayed in Notification Centre after the chat was read. Both fixed. The message tone ignored Focus / Do Not Disturb: in the bundled app it is now the notification's own system sound, so macOS silences it (D-0326). |
| Badge | behind | par | Counted locked chats and message requests, and ignored "marked unread". Fixed in the core (all apps). The Dock badge still shows a number while the app is locked, which WhatsApp does too: a count is not content. |
| Tray | par | par | |
| Keyboard shortcuts | gap | ahead | ⌘⇧U marked every chat read when none was open. Missing: new group, archive, mute, delete. In a chat's own window the commands acted on the main window. Now ⌘⇧U toggles read/unread of the chat in front; ⌘⇧N, ⌘E, ⌘⇧M, ⌘⌫ added (⌘⌫ left to text fields); a pop-out's commands act on its chat. All in the menu bar and cheat sheet. |
| Search | par | par | Checked in code. |
| Multiple windows | behind | par | Commands fixed (above). The photo viewer opened in the main window from a pop-out, and a locked chat's pop-out stayed open; now the viewer covers the chat's own window and a locked chat closes when Songbird leaves the front (D-0326). |
| Offline and wake | gap | par | After the Mac slept, the socket looked open and messages waited up to 90 s; the HTTP pool reused connections that died during sleep (its clock stops while asleep). Now: a wake reconnects at once, and kept connections are aged by the wall clock too. Open: the offline banner shows only over the chat list. |
| Performance and memory | behind | par | Timers: the app-lock watch ticked every second whenever the app was in the background, even with the lock off; screen-capture protection polled every 500 ms. Both gone (the lock wakes when its time is up, at least every 30 s). The photo cache dropped everything at 96 pictures, so scrolling back refetched all of them: now least-recently-drawn first. GIF, avatar and GIF-picker images are now released, and a failed avatar is asked again after 30 s, not every draw (D-0326). Open: `redraw()` refreshes every window. |

## Fixed here

Core (`crates/`):
- `app-core`: `mark_read` sends no receipt in a message request; `send_held_reads` sends them on
  accept. `store::read_of` (tested).
- `session`: `accept_request` sends the held receipts (if receipts are on). `delete_chat` leaves
  a group still joined. Badge rules (tested). Archived-and-kept chats notify no messages or
  reactions, calls still ring (tested). HTTP idle pool aged by wall clock too. Sync wording.
- `songbird-ffi/tests/two_cores.rs`: the request's read receipt is held until accept, then sent.

Desktop (`apps/desktop`): read only when looking; albums per D-0317 and album-wide actions;
edits keep the reader's place; call bar in the title band; Emoji tab; typing 15 s and re-said;
timer choices and words (tested); shortcuts and pop-out targeting; notification take-back; wake
reconnect; lock and capture timers; voice-note timer; LRU photo cache; group delete wording;
older-messages read retries after 3 s instead of never; `test_peer` compiles again.

## Still open (desktop), worst first

Fixed in a second pass (D-0326): history for a newly linked device and the message lost at the
linking moment; a stalled download now fails after 45 s of silence and shows Retry; the message
tone goes through the system's notification sound in the bundled app, so Focus and Do Not
Disturb silence it; the photo viewer opens in the chat's own window; a locked chat closes when
Songbird leaves the front; GIF, avatar and picker images are released; avatars aren't
re-fetched on every draw while offline.

1. Sending a link can stall up to 4 s while its preview is fetched.
2. `redraw()` refreshes every window; the chat list isn't virtualised.
3. Offline banner only over the list; "No chats yet" with everything archived; an album's list
   preview says "Photo"; the Linked devices page has a large empty area; one emoji in the picker
   draws as a box (the font lacks it).

## Android against iOS (follow-ups, not changed here)

Android makes every core call iOS makes, except push. Gaps, worst first:

1. **Push is UnifiedPush only**: no FCM fallback though the core has `set_fcm_token`; with two
   or more distributors installed it silently does nothing.
2. Videos are sent uncompressed (iOS sends 720p) and anything over 100 MB is refused; the plans
   pages promise 2/4 GB files (both apps).
3. No in-app document preview: the decrypted copy leaves the app.
4. No two-pane layout on tablets.
5. No microphone picker in calls.
6. No unread badge (`updateBadge` is empty; `core.badge()` never called).
7. No audio focus for voice notes and recording.
8. Hold-to-record has no "release to cancel".
9. The recovery key can't be printed or shared.
10. Adding a passkey needs Android 14.

Where iOS is behind Android: the link preview's Remove does nothing; iOS doesn't call
`liveElsewhere()` at launch, so a call going on elsewhere isn't offered until the next event.
