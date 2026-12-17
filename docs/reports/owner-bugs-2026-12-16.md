# Owner's bugs in the native apps, 2026-12-16 (D-0340)

The bugs the owner found testing the iOS (SwiftUI), Android (Compose) and desktop (GPUI) apps on
the songbird.chat test server. For each: what was wrong, what changed, how it was checked, and
what still needs a real phone.

Checked on: the iOS Simulator (iPhone 17e) against a local dev backend
(`scripts/dev-app-backend.sh --lan`), the Rust stack tests on the compose stack, and builds of all
three apps. Not yet checked on the owner's phones (everything with a push, a locked phone or two
real devices is marked so).

## 1. Chat scenes

**Wrong.** After making a scene pack no pictures could be added to it, and a chat could only show
a pack's first picture. There was no way to use a photo of your own, nor to choose which part of a
picture shows. The desktop app didn't draw scenes at all.

**Changed** (core `crates/session/src/scenes.rs`, new):
- A chat's scene is a pack, **a picture in it** (`object`) and **a frame**: focus point x/y,
  zoom 100–500 % and visibility (`SceneFrame`). Synced with the chat's state (`;so=`, `;sf=`).
- **A scene from a photo or a video**: `scene_from_photo` makes a one-picture pack of your own,
  kept out of the pack lists. Unused photo packs are swept.
- **Packs you made can be edited**: add pictures, remove one (`edit_scene_pack`). Packs are
  immutable on the wire, so an edit makes a new version, moves every chat using it over and
  removes the old one.
- **Live scenes**: MP4 or QuickTime up to 12 MiB and 15 s, picture only (the phones drop the
  sound track and trim longer videos). They play muted in a loop behind the messages, and show a
  still frame under Reduce Motion or Low Power / battery saver. The desktop shows the still with
  "plays on your phones" (GPUI has no video playback).
- **For both, or just for you** (direct chats only; groups stay personal). See D-0340 for the
  research. Setting a scene "for you and Ana" sends her a `SceneChange` (content field 25) with
  the pack's id and key, the picture and the frame. Her phone installs the pack, shows the scene,
  keeps her own one aside and adds a line "Ben set a scene for you both" with **Use my own**.
  Ignored from a message request.
- Scene packs you installed now sync to your other devices (`sp/<pack>` records), so a scene set
  on the phone shows on the desktop and the reverse.

**Screens** (iOS `Features/Chat/Scenes.swift`, Android `chat/SceneEditor.kt` and `SceneMedia.kt`,
desktop `info/scene.rs` and `chat/scene.rs`):
- The scene page has a live preview with sample bubbles in the chat's colours, "Choose a photo or
  video", the pictures of every pack in a 9:16 grid (tap to choose, a "+" tile on your own packs,
  long-press or right-click to remove one), "New scene pack", and "No scene".
- A full-screen editor: drag to move, pinch (or scroll on desktop) to zoom, a Visibility slider,
  Reset, and on a direct chat "Who sees this scene?".
- Photos are resized to 2560 px and saved again as JPEG, which drops location and EXIF. Live
  Photos can be used as live scenes.

**Checked:** core unit tests (frames, image types, titles); the stack test
`crates/songbird-ffi/tests/scenes.rs`, which covers request gating, a photo scene, a two-picture
pack whose second picture is set for both, Ben seeing it with its frame, Use my own, adding to a
pack, and the unused photo swept. iOS, Android and desktop build.

**Tried on the iOS Simulator:** a scene from a photo, moved and set, shows framed in the chat; a
new two-picture pack; a third picture added to it; another picture of it chosen with a stronger
Visibility. Two iOS faults turned up and were fixed:
- "Create" on a new pack did nothing: closing the naming alert cleared the pictures before the
  task that uploads them read them. They're now taken when the button is tapped.
- The editor's Cancel and Set sat under the status bar and couldn't be tapped, and pack pictures
  spilled over their neighbours in the grid. The editor now has a system bar, and each tile is a
  fixed 9:16 cell the picture fills.

**Not yet tried by hand** on Android, the desktop, or "for both" between two real phones.

## 2. "Sent" never becomes "delivered" when the other app is closed

**Wrong.** The receiving phone sent its delivered receipt only while its connection was up. A
phone woken by a push read the message and went back to sleep before the receipt left. The late
notification came from the backlog being shown as new once the app opened.

**Changed:** delivered receipts are queued in the store and sent 250 ms after delivery, on every
connect and on the 60 s tick, retried on a stale device list. Messages more than 60 s old that
arrive while the app is open (the backlog) raise no banner. iOS and Android go offline shortly
after leaving the screen (Android's new `core/Away.kt`), so the server pushes again.

**Checked:** `tests/receipts.rs` on the stack (the loss itself can't be staged there). **Needs
the owner's phones**: a closed app, a real push.

## 3. A linked tablet shows "Songbird user" and no photos

**Wrong.** The history a new device gets (and a backup) carried contacts without their profile
keys, so names and photos couldn't be read.

**Changed:** contact records carry the profile key, name, username and photo (backup schema tags
8–12). They are adopted when restored or linked, and profiles are fetched again afterwards.

**Checked:** `tests/history_profiles.rs` (fails with the export switched off).

## 4. A chat sometimes opens blank until scrolled

**Wrong.** The chat was published before its messages, and the list could load "older" pages
before it had settled at the bottom.

**Changed:** the core publishes an opened chat with its messages. iOS and Android build the
list only once loaded, start at the bottom and load older messages only after settling.

## 5. Long-press preview on the chat list

**Changed:** iOS uses a context menu with a live preview of the chat (tap it to open), and
Android a preview dialog, both with the chat's scene.

**Checked:** on the iOS Simulator, a long press shows the preview over Pin, Mute, Archive, Mark as
unread and the rest, and tapping the preview opens the chat.

## 6. Backups

**Wrong, three ways:**
1. **Restore after deleting the app failed** on iOS: "This backup can't be restored. There's no
   account on this device." Reproduced on the Simulator. The restore screen asked the core for the
   backup settings first, which needs an account. A reinstalled app has none yet. Android already
   fell back to the defaults.
2. **A backup could hang as "Backing up…"** and refuse Back up now ("A backup is already going
   on."). When iOS ended the background time (or Android stopped the job), only the Swift task or
   Kotlin coroutine was cancelled. The core's run went on, froze with the app, and kept its
   "running" mark.
3. After a backup that found nothing new, the page said "Last backup · 0 bytes" (what that run
   uploaded), which reads as an empty backup.

**Changed:**
1. iOS restores from Songbird's servers when the device has no settings of its own
   (`BackupSettings.fresh`).
2. The core runs each backup in its own task, and `stop_backup` ends it cleanly. The last backup
   stays whole, and the next run reuses what was uploaded. iOS calls it when the background task
   expires, and gives an on-screen backup time to finish when the person leaves the app. Android
   calls it from `onStopJob`.
3. "Last backup" shows the backup's size.

Also: the local dev backend (`scripts/dev-app-backend.sh`) now runs the backup vault, so backups
can be tried against it. The test server already does (`/v1/vault` answers 404 without
credentials).

**Checked:** on the Simulator, backup to Songbird servers and Back up now again; delete the app,
reinstall, restore with the recovery key. The stack test `tests/backups.rs` now freezes a backup
on a place that never answers, stops it, and checks that Back up now works again.

## 7. "Settings couldn't sync with the server just now"

**Wrong.** One failed sync showed the banner, and only a sync that brought changes cleared it.

**Changed:** passing failures stay quiet for three tries (2, 4, 8, 16 s apart), and any sync that
goes through clears the banner.

## Also fixed in passing

- A first launch showed the toast "There's no account on this device." on the welcome screen
  (the app-lock check asked the core before there was an account), on iOS and on Android.
- **A crash this work brought in, found by hand:** the iOS app died at launch once a direct
  chat existed. BoltFFI writes a record of plain numbers as its memory, padding included, while
  the bindings read it field by field; the new `SceneFrame` (three `u16` and a `u8`) carried a
  padding byte, so every field of `ChatEntry` after it was read one byte off. A channel happened
  to decode. The frame's strength is now a `u16` (no padding), and
  `a_scene_frame_is_written_as_the_bindings_read_it` pins its bytes. The other padded records in
  the FFI (`RestoreResult`, `LockStatus`) are only ever read last or passed by value, so they
  decode correctly today.
- **Records read as missing during a settings sync, found by CI:** while a sync held the
  account's records, every read saw only the edits made meanwhile. A chat's state read then
  came back as the default, so a scene pack edited during a sync moved no chat to its new
  version, and the photo clean-up could have removed a photo scene still in use. Reads now go
  to a copy of the records as the sync took them, with the edits made meanwhile on top
  (`records_stay_readable_while_a_sync_holds_the_replica`).
- The end-to-end tests drive the app core directly, so since receipts wait in a queue they now
  send it after taking their mail, as the app's session does.

## Not done

- Delivered receipts in groups (MLS) and decrypting in the notification service extension
  (GAP-4) are unchanged.
- Live scenes don't play on the desktop (no video in GPUI), and the desktop can't trim videos.
- Everything above still needs a pass on the owner's phones.
