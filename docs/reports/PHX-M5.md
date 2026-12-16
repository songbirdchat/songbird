# M5: the desktop app in GPUI

Milestone M5 of `PHX-plan.md`: the desktop app (`apps/desktop`) in GPUI for macOS, Windows and
Linux, on the Rust core from M1 and M2, called directly (no bindings). The plan asks for parity
with the NSH app on the three desktops: tray, menus, windows, shortcuts and notifications
included. The NSH app (`apps/ui`) is the frozen reference: it was read, never changed.

**Result: the desktop app runs every area of the NSH app on the real core, with no mocks, on
macOS. On Linux it builds with no warnings and runs in GNOME. Windows wasn't built in M5: the
Windows VM's disk is full.** Of the 287 feature IDs in `PHX-features.md`:

| Status | Count | Meaning |
| --- | --- | --- |
| done | 195 | driven and seen on this Mac (or on Linux), with a screenshot, a tree or a commit; 5 of them still need the owner for a part |
| decided | 38 | a D-entry says the desktop does it differently or not at all |
| n/a | 17 | phone-only, or not something a desktop does, each with its reason |
| open | 37 | built but not driven (21), waiting on the owner (10), the backend (4) or the core (2) |

"Done" here is stricter than in M3 and M4: it means the screen was driven on the real core and
looked at. What is built but wasn't driven is counted open, with the reason, unless a decision
covers it. Nothing is mocked: where something waits, the screen says so in plain words, and no
switch is shown that can't act.

The design follows D-0284 (D-0248's best of both designs on a desktop): the platform wins for
menus, window chrome, shortcuts, focus, text editing, alerts and file dialogs; NSH wins for the
content (rows, bubbles, composer, call screen, panes, copy, colours, icons).

Decisions D-0280 to D-0305, on top of the M0 gate (D-0191, D-0192, D-0193).

## What was done

### 1. The foundation

Paths are under `apps/desktop/` unless they start with `apps/ui`, `crates/` or `tools/`.

- **The core in the app.** `src/core/` starts the core once and mirrors its observables into one
  GPUI entity on the main thread (`core::model`); async calls run on the core's runtime and
  answer on the main thread (D-0280). The vault key lives in the Keychain, DPAPI or the Secret
  Service (`src/core/platform.rs`); on Linux with no keyring it is the user's own file and the
  app says so (D-0283). Call media go through the desktop's copy of the LiveKit adapter
  (`src/core/media.rs`, D-0281). Foundation commit 75ad892.
- **Tokens and icons.** `src/design/` draws NSH's generated tokens (`tools/gen-tokens`, the
  `rust_palettes_equal_theme_json` and `rust_numbers_and_themes_equal_the_sources` drift tests)
  and NSH's Lucide glyphs (`assets/icons/`, checked by `desktop_has_every_icon_unchanged`). One
  code path draws the Apple, Fluent and Adwaita skins.
- **The shell.** `src/shell/` owns navigation (`nav.rs`: keyed pages, the open chat, the info
  pane), the floating panes and destination bar, the layers (palette, lock, call, sheets and
  menus, toasts) and the screen reader's announcements.
- **Areas behind small contracts.** Each area lives in its own module behind the few functions
  its `mod.rs` names (D-0280), so ten areas were built side by side and merged without touching
  each other's files. The seams between them came first (dabd6e9, 36c1b01).
- **Running it without a screen.** The Mac's screen was locked for the whole milestone. A
  development driver (`src/dev.rs`, D-0285, only in development builds) presses controls through
  the accessibility tree VoiceOver reads, types, sends keys, resizes, writes the tree and renders
  the window's own last frame to a PNG. Headless test peers (`examples/test_peer.rs`, a real core
  each) play the phone and the other people. Every screenshot below is the app's own frame.
- **The screen-reader gate.** `examples/a11y_gate.rs` passed on macOS and Linux in M0 and on
  Windows at 2405ee9 (D-0192); acc2646 made VoiceOver say which chat is open.
- **The bundle.** `scripts/bundle-mac.sh` makes an unsigned `Songbird.app` from a built binary,
  with NSH's icon, id and usage texts (bbe3bc3, D-0289). Signing is the owner's.

### 2. The areas

| Area | Where | Commits |
| --- | --- | --- |
| Foundation: core, shell, design, driver, test peer, link flow | `src/core/`, `src/shell/`, `src/design/`, `src/dev.rs`, `src/onboarding/` | 75ad892, dabd6e9, 36c1b01, bbe3bc3, c666337, 71db579 |
| Plans, invites, help | `src/plans/`, `src/help/` | 0b22425, d1291dc, f0cd138, 12e2b7b, 40f0388 |
| Desktop: window, menus, shortcuts, palette, tray, notifications, login item | `src/desktop/` | f0f1855, fbd5bac, 881bcec, fe54bb4, ac5d91e, d1dd324, c2223d1, 14fd65e, 04a10c5 |
| You, profile, account, devices, server, about | `src/you/` | 67de581, 5be3d60, 80b59f3, 3960508, 901f0e8, 40f7740, 546b0d0 |
| Calls | `src/calls/`, `src/core/media.rs` | dc0467b, a24b34c, c3c2c79, 26f698c, c97f798, 4a18247 |
| App lock, backups, Link this device | `src/lock/`, `src/backups/`, `src/onboarding/` | f837018, 77b263b, 1f03ac1, 91cb30d, a49b079 |
| Settings pages | `src/prefs/` | bdecdb4, b948e3e, bd36606, 9e3adde, 4707eab, 756df75, 19a0944, c14fc5a |
| Info pane, groups admin, safety number | `src/info/` | c7da378, 0d449ff, c8cb50d, 13a0db7, 977f603, ef002b9, 22304d3, 1754919, 4a7cb77, 683ae0b |
| Chat list, new chat, spaces, channels | `src/chats/`, `src/spaces/` | b84ea36, feaf408, ce94b10, 463fbc6 |
| Message kinds, attach, picker, viewer, sounds, maps | `src/rich/` | 12d30dc, 4937c44, 70a1805, a0ddfc2, a07df60 |
| The conversation and composer | `src/chat/` | 6a7f839, bbf7a82, f0f0b91, ed9bc47, f71a1e1, 6ff4081, 16b13ac, 3f1ba14, 3d2c4c7, 884d766, fa0e693, 21b2d4c |
| Merging and the lead's fixes | across | 8e3839b, 3aecbd8, b6e9295, be79b89, 240ab25, 79a0805, ae5063f, 84c776a, 0627ad6, 90ec13b, 2d826df, 0f46e38, 0b95b95 |

Decisions were written in c666337 (D-0280 to D-0289), 71db579 (D-0290) and 680b870 (D-0291 to
D-0300). New crates, each in its own commit: `raw-window-handle` (already under GPUI),
`tray-icon` and `muda` (Windows only), `cpal`, `symphonia` (aac, isomp4, wav, pcm only, with a
per-crate MPL-2.0 exception in `deny.toml`), `emojis`. `cargo tree -i openssl-sys` stays empty.

How the desktop does what the phones do with their own frameworks:

| Need | Desktop | Decision |
| --- | --- | --- |
| Registering | none: the phone links the desktop | D-0208 |
| Vault key | Keychain, DPAPI, Secret Service; a 0600 file on Linux with no keyring, said plainly | D-0283 |
| Menu bar and tray | NSStatusItem on macOS; `tray-icon` on Windows; none on Linux | D-0295 |
| Notifications | GPUI's system notifications, one per chat, Mark as read, no Reply; only from the bundle | D-0294 |
| Open at login | SMAppService, the Run key, XDG autostart | D-0295 |
| Buying a plan | the EU provider's checkout in the browser, then polling; no store | D-0293 |
| Sharing | copies to the clipboard and says so | D-0293 |
| Sounds and voice notes | `cpal` for every sound, `symphonia` to decode | D-0292 |
| Call camera | AVFoundation on macOS; none yet on Windows and Linux | D-0299 |
| Backups' recovery key | the desktop's own, behind a device check | D-0298 |
| What only the phone may change | shown read-only, with one sentence | D-0297 |
| Pictures | the `image` crate, JPEG, PNG, GIF and WebP | D-0286 |

### 3. Seen on this Mac

macOS 27.2 on Apple silicon, the screen locked, driven by the development driver against the
development backend on the LAN, with headless test peers as the phone and the other people. The
app is always a linked desktop of a test peer's account.

- **Linking.** The link code, the two-step PIN with a wrong PIN refused (`link-pin-wrong.png`),
  then the main window. The passkey path asked the system and got NotAllowed, as an unsigned app
  does (D-0298).
- **The merged app** (`conversation.png`, `album.png`, `viewer-reply.png`, `popout.png`):
  messages both ways, a request accepted, Delivered receipts, a reply; `*bold*` and `_soft_`
  drawn as bold and italic; the unread divider; a photo with a caption and an album of five as
  one 2×2 grid with "+1", its other items with no rows of their own; the viewer's "1 of 6" and
  its Reply landing in the composer ("Reply to Mara Ionescu: Photo · Sunset over the river"),
  sent and Delivered; the picker's Emoji tab putting "grinning face" in the composer; a chat
  popped out into a window of its own with no Back, where Escape left it open.
- **Chats** (`chat-list.png`, `requests.png`, `space-home.png`): the pinned grid, Needs a reply
  and Recent, unread counts, the row menu (pin, mute with its durations, archive, favourite,
  add to list), Archived, Favourites, message requests accepted into the inbox, search
  highlighting a match, a new group, a new space with groups, members and its invite link, Find
  channels by link, up and down through the rows.
- **The conversation** (`message-menu.png`, `selection.png`, `mention.png`, `narrow-chat.png`):
  header with presence, typing and "2 people"; the More menu; search "1 of 11" reaching older
  pages; paging to the start of a 140-message chat; day labels and runs; nudges; jump to latest
  with its count; a quote and a search hit scrolling and flashing; the message menu with the
  reaction row; reply, copy, forward, star, pin, edit, info, select, delete for me and for
  everyone; a mention picked from `@ma`; drafts shown in the list and given back; the request
  and blocked bars; the timer; 420×760 narrow.
- **Message kinds** (`message-kinds.png`, `attach.png`, `viewer.png`): photos, albums, files,
  voice notes (played, not heard), polls with votes, an event with RSVP, a contact saved, a place
  with its sheet, stickers, view once (opened, then gone); the attach menu; the staging sheet
  with HD and a refusal past the limit; the viewer with zoom, star and forward; the packs page.
- **Info** (`group-info.png`): a person's and a group's info in the third column and folded when
  narrow; links, the timer and scene, block (read-only on a linked desktop, D-0297); the safety
  number compared by reading its digits; group admin both ways: members, roles, permissions, the
  invite link turned off, join requests, the change log, edit, exit, remove, a moderator's delete;
  starred rows opening their message; "Chat themes come with Plus." on a free account.
- **Calls** (`call-incoming.png`, `call-video.png`, `call-group-grid.png`, `call-mini.png`,
  `calls-missed.png`): ringing and answering both ways, mute with M, ⇧⌘H hanging up, decline,
  busy, a missed call after 120 s in red in the Missed tab, call info; the peer's video drawn;
  a group of three in the grid and speaker view with a raised hand and participants; a voice-only
  group; Verify, Devices and More; the mini player and the narrow return bar; a call link made,
  copied, joined by a guest through the lobby and admitted.
- **You and settings** (`you-list.png`, `settings-account.png`, `linked-devices.png`,
  `storage.png`): the profile card, presence pills with their own shapes, status "At work" for
  4 hours then cleared, search over 37 settings, name and about saved live, a taken username,
  links, Account, Linked devices with a rename, Server connection with Reconnect, What Songbird
  can see, About and the licences (1,008 components). Privacy's read receipts, Appearance's Light
  and a new tone each reached the peer through settings sync; contacts both ways; lists in the
  order the peer sees; a broadcast to two peers; starred messages opened and unstarred; storage
  and network usage; Presence Away and back.
- **Lock and backups** (`lock-wait.png`, `backups-on.png`): a passcode typed twice and a mismatch
  refused; locked at launch; five wrong tries then 30 s, kept across a restart; ⌘K and Escape
  blocked while locked; the cover; Chat backup off, the wizard to Nextcloud (fields only), the
  key behind the device check, done, on with its status; a real restore on a second linked app.
- **Plans and help** (`subscription.png`, `help-search.png`): the Free plan, the EU prices,
  Get Plus answered "This server doesn't take payments, so nothing was charged.", invites and
  Invite a friend (codes masked in the run's text, no code kept in a screenshot), help search and
  an article, Contact us up to the server's "isn't offering this yet", the support log, good
  standing.
- **The desktop's own** (`palette.png`, `shortcuts.png`, `desktop-settings.png`): the window
  opened at its saved place and size after a restart; ⌘1–4, ⌘, ⌘/ ⌘] ⌘N ⌘F ⇧⌘U; the cheat sheet;
  the menu bar's items chosen; the menu bar icon's unread count and its Open, New chat, Quit;
  closing hid the window and the Dock brought it back; the ⌘K palette; Desktop settings; the Dock
  badge going 1 → 0; a message sent from the pop-out reaching the peer.

### 4. Linux and Windows

- **Linux** (Ubuntu 26.04.1 LTS, aarch64, GNOME on Wayland, AT-SPI 2.60.4, in a VMPal VM): built
  from the branch at 84c776a with zero warnings; it needed `libasound2-dev` and the GIO, GObject
  and GLib link arguments (be79b89). It runs in GNOME. Linked to a test peer playing the phone;
  messages from a second peer arrived; a voice call from her was answered and ended over AT-SPI,
  and the Calls history read "Mara Ionescu, Incoming voice call, 17:25, 15 sec". After 240ab25
  every control is named for Orca. The trees for Calls, a conversation and You, read and pressed
  as Orca does, are in `linux-atspi-run.log`. Not done on Linux: typing (the VM's screen was
  locked, and GPUI's text entry doesn't take AT-SPI's insert_text), a tray (none on Linux,
  D-0295), notifications. At the end the merged source (2d826df) was rebuilt in the VM: no
  warnings, and the app starts in GNOME; it wasn't driven again, because the locked screen's
  display had gone to power saving and the compositor sent the window no frames. The runs above
  are from 84c776a.
- **Windows**: not built or run in M5. The Windows VM's disk is full (124.7 of 124 GB). The last
  Windows run is the M0 screen-reader gate at 2405ee9 (UI Automation). The Windows tray
  (`tray-icon`, 04a10c5) and the Run-key login item are written but compiled only for macOS here,
  so they have never been compiled for Windows.
- **macOS** is where everything in section 3 was seen. VoiceOver itself wasn't listened to in M5:
  the driver reads the same tree, but a person should listen once (D-0285).

## Bugs found and fixed

- The ⌘K palette panicked on Enter, and it read itself while acting (d1dd324).
- Orca on Linux read none of the app's plain text: AccessKit names a Label node from its value
  there, not its label. Text read by itself now carries its words as both (240ab25, swept to
  every area; ae5063f for message bodies, the viewer, voice and maps; 90ec13b for the
  conversation).
- Linux didn't link: webrtc-sys leaves GIO and GLib for libwebrtc's screen-capture portal to the
  app (be79b89). Release and Linux builds had warnings (b6e9295); debug builds warned about
  Apple's compact unwind limit (3aecbd8). The release binary is 5.5 MB.
- The Chats tab's unread count was read twice, once by its badge (84c776a). Segmented controls
  didn't name their tab list (0627ad6). A field's hint and problem weren't read (901f0e8). A row
  with a value it can't change was offered as a button (13a0db7).
- GPUI's text input sends Change on Enter and blur, which undid a username's problem (40f7740).
- Logging this device out erased it off the core's threads; the alerts now say Log out here and
  Forget (3960508). Alerts named their action like the row behind them (1754919, D-0291).
- A banner widened its page (f0cd138); a group's avatar wasn't its own photo (c7da378); the
  group grid overflowed the stage and video lost its round corners (c3c2c79); New call stayed
  open after its call started (c97f798); Chat backup's sheet hid Cancel and Save (91cb30d).
- In the conversation: a picked mention didn't replace what was typed (bbf7a82); a closed menu
  didn't give the keyboard back (f0f0b91); an edit put the caret at the start (f71a1e1); the
  timer's words differed from the sheet's (16b13ac); a blocked chat offered an Unblock the server
  refuses (3f1ba14); after accepting a request the composer didn't take the keyboard (884d766);
  the time tip covered the open menu (fa0e693); Page Up from the newest message did nothing
  (21b2d4c).
- At the merge: the pop-out's Back acted on the main window, the viewer's Reply and the picker's
  emoji reached nothing, and an album's later items had rows of their own (90ec13b); the list's
  preview showed `*` and `_` marks, and an album of five chirped five times (2d826df); the
  viewer's Forward and its keys after closing (a07df60); the merged tests didn't compile
  (8e3839b); the test peer's commands clashed (`joingroup`, `savecontact`, one `star`, one
  `photo`, 79a0805).
- Choosing the destination already showing left its pages open (SH-3, 0f46e38). A notice's tone
  played only on macOS, through NSSound; it now goes through the cpal tone player everywhere
  (0b95b95, D-0292).
- The driver pressed the first control whose name only started with the one asked for, which
  hit alert buttons (1f03ac1, 6ff4081). A licence file carried only its name (546b0d0).

## What waits on the owner

- **Signing and notarisation.** `Songbird.app` is unsigned (D-0289). The signed bundle is what
  macOS needs for notifications (DT-10, MSG-95), the login item (DT-8), passkeys with the
  Associated Domains / webcredentials entitlement (ON-14, BE-18, D-0298), Touch ID's prompt and
  the privacy prompts for the camera and screen recording (CL-6, CL-13). Windows needs
  Authenticode before the tray icon gets its GUID (D-0295). Windows and Linux packages are still
  to be chosen.
- **The Windows VM.** Its disk is full. With room, the desktop can be built and run there: the
  tray, the Run key, the skin, UI Automation over the whole app.
- **Stores and consoles.** The EU payment provider for a real checkout (PL-3, PL-6). On the
  development backend: Family (`/v1/family` answers 503, PL-5), support tickets and the support
  key (PL-10, GAP-10), the backups store (503 for Songbird's servers), records and key
  transparency (503 by the end, "Settings couldn't sync"), a GIF provider, map tiles (MSG-98,
  BE-23).
- **A Plus account**, to see a chat's theme on its conversation (CO-9) and switch app icons
  (BE-22).
- **Product calls**: multi-account (GAP-6), cloud drives' OAuth apps (GAP-7), a language and
  accent picker (GAP-9), the release token and support keys (GAP-10).
- **Checks by hand**, collected from the areas:
  - signed app: notifications allowed, a banner per chat, the tone, Mark as read, a click
    opening its chat, muted and quiet chats silent; Open at login round trip; the menu bar
    feather in light and dark;
  - VoiceOver over the palette, the cheat sheet, toasts, the lock and the backup wizard's
    errors; chat rows read once; Tab order across the presence pills; hover and Tab in info;
  - sounds: the ringtone, tone previews, voice notes through the speakers, sound stickers;
    recording a voice note;
  - the camera and screen-recording prompts, then our own camera's frames and a screen share;
    the mic meter; a remote mute from a phone;
  - Touch ID; Block screenshots against a real recording; the folder and save panels; a real
    Nextcloud or S3 backup; Show a new code after 10 minutes;
  - the photo picker for a profile and a group; Copy link, QR and Reset; on a main phone: PIN,
    passkeys, recovery key, account report, Delete, Link a device, Log out a device; a supervised
    child's Parental controls; Learn more;
  - a real file drag into the chat; trackpad scrolling into older pages and trackpad zoom in the
    viewer; hover tooltips with a real pointer; the nudge shake; album cells off screen; album
    photos finishing their download (in the last run they stayed blurred);
  - Return and Space on a chat row (the driver sends key-down only); Block and Delete confirmed;
    a chat locked with a passcode; Open in new window; Leave space; the offline banner;
  - the viewer's Save and Delete, `~/Pictures`; documents and videos in the system's apps; a
    real pack install; export chat; pasting a copied link or safety number;
  - a real paid checkout; Family on a backend with `/v1/family`; a sealed ticket with the
    support key; the Limited banner and appeal; share text pasted into another app.
- **Core** (owner: core):
  - the first message after linking isn't delivered to the new device (multi-device fan-out);
  - the first notice from a new contact is titled "Songbird user xxxx" before their profile
    arrives; link joiners without a profile show the same;
  - a guest in another account's link call never decrypts the admin's media ("Can't decrypt"):
    key rotation for guests in `crates/session/src/calls.rs`;
  - calls-media's PCM audio sender has no track mute, so a test peer's mute can't be seen;
  - no API to change the proxy or endpoint of an existing account, and no getter for the one in
    the vault (SET-21, BE-6);
  - one notice per album item (the desktop now chirps once per chat in 2 s);
  - blocks are per device and not synced: a linked desktop can block but never unblock, and the
    phone's unblock never reaches it;
  - a username is known only if typed on this device, so mentions offer only those;
    contacts have no presence;
  - `forget_this_device` leaves the device in the server's list; `revoke_link` writes "";
    join requests' second value is an age in seconds and requesters are nameless ("Someone
    new"); a Family seat can't be told pending from joined;
  - `RecoveryKey::parse` isn't exported and restore reports no stages.
- **Desktop, still to build** (owner: the next desktop pass): a camera on Windows and Linux
  (D-0299). Call rows, Escape on pushed pages, the grid tile's corner, the Subscription row's
  plan, a list row opening its list and "Linked", then Continue, were built and seen after the
  first report (see the rows).

## Not seen on screen

Each builds; none was driven on this Mac or on Linux yet.

- **Desktop.** Notifications reaching Notification Center (they need the signed bundle);
  open at login registered (it would change the owner's Mac); the Windows tray and Run key;
  Linux's XDG autostart; timed mutes ending over time.
- **Conversation.** Songbird links in messages; the wallpaper behind a chat; a file dropped on
  the window (the driver's `files` goes around `on_drop`); link cards in text bubbles; a video
  bubble; Retry after a failed send; announcement-only and channel bars; Clear chat; the voice
  recorder; the upload ring; saving to `~/Pictures`; a map with tiles.
- **Chats.** A chat locked behind the passcode; the offline and Limited banners; Leave space;
  Return on a row.
- **You and settings.** The photo picker; the username link's Copy, QR and Reset; PIN, passkeys,
  the account report and Delete on a main device; Link a device from a pasted code; high
  contrast and reduce motion; the app icon switch; tone previews heard; archive all, clear all
  and export confirmed.
- **Calls.** The microphone explainer (already allowed); our own camera's frames and screen
  sharing (privacy prompts); Revoke and Clear history confirmed; the ringtone heard; the mic
  meter.
- **Plans.** The paywall sheet; Manage with a paid plan; the Family manager; a ticket's thread;
  the Limited and Suspended banners and the appeal.
- **Lock and backups.** Touch ID; Block screenshots against a real capture; the folder and save
  panels; real Nextcloud and S3; the printable key sheet.
- **To watch.** Runs in the areas before the merge showed "No chats yet" beside an open chat and
  after a restore; the merged app's list showed its chats in every later run. Toasts draw above
  the lock screen, as the layer order puts them; check none carries a message's words while
  locked.

## Every feature ID

Status: **done** (driven and seen), **decided** (a D-entry changes or drops it), **n/a** (with
the reason), **open** (with what it waits on and who). Screenshots are in `docs/reports/PHX-M5/`;
"run" means seen in that area's run through the driver, with its tree. Most screenshots come
from those runs, before the areas were merged; `conversation.png`, `album.png`,
`viewer-reply.png`, `popout.png` and `linked-devices.png` are from the merged app.

## 1. Shell and navigation

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| SH-1 | Onboarding, then phone or wide shell | done | 75ad892; `shell/root.rs` (Link this device until linked, then the panes; one pane below 760 pt); `link-pin-wrong.png`, `conversation.png`, `narrow-chat.png` |
| SH-2 | Layers over everything | done | `shell/root.rs`: palette, lock, call, sheets and menus, toasts, announcements in that order; nothing under the lock is drawn, so nothing reaches a screen reader (`lock-wait.png`); calls ring above the lock |
| SH-3 | One push stack, no double push, re-tap pops | done | `nav::push` never pushes a key twice; choosing the destination that's showing closes its pages (0f46e38): You → Privacy → You again showed "Choose a setting." in the tree. Escape goes back as Back does: Privacy → Last seen closed one page a press, and in a narrow window chat info went back to the conversation, then the chat closed |
| SH-4 | Info pane (third column) | done | `info/`, `nav::show_info`; third column with a close header, folded when narrow (info run); `group-info.png` |
| SH-5 | Tabs, kept mounted, 999+ badge | done | Four destinations kept; "999+" in `design/parts.rs`; the count said once in the tab's name (84c776a); Linux tree "Destinations" (`linux-atspi-run.log`) |
| SH-6 | Floating panes on a canvas | done | `shell/root.rs` (list, conversation with its own stack, info); every screenshot |
| SH-7 | Empty-pane states | done | `shell/root.rs`; "Songbird for desktop" (`palette.png`), "Choose a call…" (`call-incoming.png`), "Choose a setting." (`you-list.png`) |
| SH-8 | macOS hidden title bar | done | `desktop/shell.rs` (transparent title bar, traffic lights at 12, 12), the drag band in `shell/root.rs`; the system's title bar on Windows and Linux (D-0284) |
| SH-9 | Chats header, banners, search, unread toggle, lists capsule | done | b84ea36; search "stati" highlighted, Unread, the capsule, Chat lists (chats run); `chat-list.png`. The offline and standing banners are built, not seen |
| SH-10 | One-time announcement card | decided | D-0300: no card until the server signs notices; NSH's card is fixed text telling you to link your computer |
| SH-11 | Spaces tab with New space | done | feaf408; New space "Book club" made, groups added (chats run); `space-home.png` |
| SH-12 | Accessibility announcements | done | `desktop/announce.rs` (one live region per window), toasts said as they appear (fe54bb4); Orca trees on Linux |

## 2. You tab and settings

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| SET-1 | You tab | done | 67de581, 5be3d60; profile card, presence pills with their own shapes, Set a status, the call-out, My QR code (`you-list.png`) |
| SET-2 | Search settings and deep links | done | 67de581; 37 entries, search-only deep links included (you run) |
| SET-3 | Row groups in order | decided | D-0296: no rows for Lists, Presence and nudges, Proxy (search leads to their pages); rows for Backups and About; Desktop and Keyboard shortcuts present. The Subscription row names the plan through `plans::plan_name` ("Subscription, Free" in the tree; Plus and Family not seen, dev accounts are free) |
| SET-4 | Selected row wash and bar | done | `design/rows.rs` (a wash and a bar, so it reads without colour); `settings-account.png`. Top-level pages still show Back |
| SET-5 | Profile | done | Name and about saved live, the username check and a taken name, links added, removed and refused (you run). Photo picker and the link's Copy, QR and Reset built, not driven (check by hand) |
| SET-6 | Status sheet | done | "At work" for 4 hours, then Clear (you run) |
| SET-7 | Account | done | Security notifications, "Invites: 5 left", Delete if I'm away read-only on a linked desktop (D-0297) (`settings-account.png`). Request info and Delete are the main phone's |
| SET-8 | Account security | decided | D-0297: on a linked desktop the PIN and passkeys are shown read-only; D-0298: the recovery key only after `lock::confirm` (you run) |
| SET-9 | Privacy | done | bdecdb4; read receipts off reached the peer (prefs run) |
| SET-10 | App lock settings | done | f837018; wide and narrow (safe run); Touch ID built, not driven (by hand) |
| SET-11 | Privacy centre | done | 80b59f3; the lists and topic cards (you run); Learn more not pressed |
| SET-12 | Chats settings | decided | 9e3adde; wallpaper and reactions reached the peer (prefs run). D-0249: the wallpapers are named for their hues. Archive all, clear all and export confirms not pressed |
| SET-13 | Appearance | done | Light reached the peer as its theme; the icon list with the Plus ones locked (prefs run) |
| SET-14 | Notifications | done | Tone "Tweet" reached the peer; the tone lists (prefs run). Previews not heard (by hand) |
| SET-15 | Storage and data | decided | 4707eab; manage, network usage, each chat's files (prefs run, `storage.png`). D-0296: auto-download follows the Wi-Fi column on a computer and says so |
| SET-16 | Contacts | done | 756df75; added, edited and deleted both ways (prefs run) |
| SET-17 | Lists | done | 19a0944; made, moved, renamed, deleted; the peer sees the order (prefs run). A list row opens Chats with that list chosen, as NSH's does (`list-opens.png`) |
| SET-18 | Broadcast lists | done | 19a0944; both peers received the broadcast (prefs run) |
| SET-19 | Starred messages | done | c14fc5a; opened in its chat and unstarred on every device (prefs run) |
| SET-20 | Presence and nudges | done | Away chosen and back to Online (prefs run); per-person Nudges in info |
| SET-21 | Proxy | open | Core: no API changes the proxy or endpoint of an existing account. Server connection shows the proxy's host read-only (D-0296) rather than a dead switch |
| SET-22 | WhatsApp chats | decided | D-0296, D-0184: the page says the bridge isn't open, nothing is linked, no controls (prefs run) |

## 3. Onboarding

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| ON-1 | Frame | done | `onboarding/flow.rs`: the 440 pt card, Back slot kept (`link-pin-wrong.png`) |
| ON-2 | Welcome | decided | D-0208: the desktop's Welcome offers Link this device only (safe run) |
| ON-3 | Invite code | decided | D-0208: a desktop never registers |
| ON-4 | Username | decided | D-0208 |
| ON-5 | Creating | decided | D-0208 |
| ON-6 | Claim username | decided | D-0208 |
| ON-7 | Profile | decided | D-0208: the profile is the account's, set on the phone |
| ON-8 | Recovery key | decided | D-0208; the linked desktop's own key is under Chat backup (D-0298) |
| ON-9 | Backup offer | decided | D-0208; Chat backup is in You (BK-*) |
| ON-10 | Notifications permission | decided | D-0208, D-0294: Desktop settings say notifications need the installed app |
| ON-11 | Who do you want to talk to? | decided | D-0208 |
| ON-12 | Welcome back | decided | D-0208: the only way in is linking |
| ON-13 | Restore | decided | D-0208: restore is Chat backup's on a linked desktop (BK-6) |
| ON-14 | Link this device | done (needs owner) | 75ad892, a49b079; link code, two-step PIN, wrong PIN (`link-pin-wrong.png`); the passkey path gets NotAllowed on an unsigned app (D-0298). "Show a new code" built, not driven; "Linked" and Continue shown on a fresh copy linked to the peer phone, Continue opening the app (`linked-continue.png`) |
| ON-15 | Lost key | decided | D-0208 |

## 4. Devices, safety numbers, supervision

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| DEV-1 | Linked devices | done | 67de581; the list with This computer and the plan's limit (`linked-devices.png`) |
| DEV-2 | Link sheet | decided | D-0297: the server refuses linking from a linked device; the page says the main phone links (`linked-devices.png`) |
| DEV-3 | Device sheet | done | Rename driven ("Device renamed", you run); Log out a device is the main phone's |
| DEV-4 | Safety number | done | `info/safety.rs`; both avatars, digits, QR, Copy, Mark as verified (info run); compared by reading, since a desktop has no scanner (D-0300) |
| DEV-5 | QR schemes | done | Core `crates/session/src/codes.rs`; the link code's QR drawn (`design/qr.rs`) and read by the peer in every link |
| DEV-6 | Parental controls, parent | n/a | Set up phone to phone in person; the desktop holds neither end (D-0108). `you/parental.rs` says whether a parent supervises (you run) |
| DEV-7 | Parental controls, child | n/a | As DEV-6 |
| DEV-8 | Rules enforced on the child's phone | n/a | The child's phone; core `supervision.rs` |

## 5. Backups and transfer

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| BK-1 | Backups off | done | 77b263b; the call-out (safe run) |
| BK-2 | Backups on | done | Status card, each problem's fix, second destination, Back up now (`backups-on.png`); the dev backend's store answers 503 |
| BK-3 | Destinations | done (needs owner) | Songbird servers, an encrypted file, Nextcloud's fields (safe run); iCloud, Google Drive, OneDrive and Dropbox greyed with the core's reason (GAP-7). Real Nextcloud and S3 not tried |
| BK-4 | Options | done | Media, Daily / Weekly / Monthly, Turn off (safe run) |
| BK-5 | Wizard | done | Why, where, the key behind `lock::confirm` with the last-group check, options, done (safe run, D-0298) |
| BK-6 | Restore | done | A real restore on a second linked app (safe run); one indeterminate stage, the core gives none |
| BK-7 | Phone-to-phone transfer | n/a | [phone] |
| BK-8 | Below the screens | done | Core `backup.rs`: the desktop's own recovery key, the scheduler while Songbird is open, a restore |

## 6. Plans, invites, help, support

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| PL-1 | Subscription page | done | 0b22425; `subscription.png` |
| PL-2 | Catalogue | done | The EU provider's prices: Free 5 devices and 2 GB; Plus €2.99 / €29.99; Family €4.99 / €49.99 for 6 (`subscription.png`) |
| PL-3 | Paywall and purchase sheet | done (needs owner) | Get Plus answered "This server doesn't take payments, so nothing was charged." (plans run). The paywall sheet is built, not driven |
| PL-4 | Manage subscription | done | The Free plan's page (plans run); Cancel / Keep and phone-bought states built, not driven (no paid plan on the dev backend) |
| PL-5 | Family | open | Backend: the dev backend answers 503 for Family invites. The empty state and a bad join link driven; the manager view, join and leave built, not driven. Core can't tell a pending seat from a joined one |
| PL-6 | Below the screens | decided | D-0293: the EU provider's checkout in the browser, polling, Restore; no app store |
| PL-7 | Invites | done | 12e2b7b; codes and the link shared to the clipboard (D-0293); no code kept in a screenshot |
| PL-8 | Invite a friend | done | On a linked desktop the core refuses the link ("Only your main phone can share your invite link."), so it shows the codes and "5 invites left" (plans run) |
| PL-9 | Help | done | d1291dc; the 10 articles, search, Was this helpful (`help-search.png`) |
| PL-10 | Contact us | done (needs owner) | Topics, the message, redacted logs; sent up to the server's "isn't offering this yet" (dev 503, GAP-10) |
| PL-11 | Support logs | done | The scrubbed log (plans run) |
| PL-12 | Service status, Replay welcome, licences | done | About and the licences (1,008 components), Replay welcome as a sheet (D-0296), Service status in Help (you and plans runs) |
| PL-13 | Account standing | open | Built, not driven: the test account is in good standing (status page seen); the Limited and Suspended banners and the appeal need such an account (backend) |

## 7. App lock and privacy cover

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| LK-1 | Locks at launch and after the delay | done | f837018; locked on relaunch (safe run) |
| LK-2 | Lock screen | done | Wrong passcode, five tries then 30 s, kept across a restart, ⌘K and Escape blocked (`lock-wait.png`). Touch ID built, not driven |
| LK-3 | Set a passcode; PBKDF2 | done | Typed twice, a mismatch refused (safe run); core `applock.rs` |
| LK-4 | Privacy cover | done | The cover drawn (safe run); Block screenshots sets `sharingNone` on every window (`lock/state.rs`), not checked against a real capture |

## 8. Server connection

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| SV-1 | Status banner | done | "Connected. Signed in with this device's key." (you run) |
| SV-2 | Advanced addresses | decided | D-0235, D-0296: every address shown read-only |
| SV-3 | Registered device | decided | D-0247 drops Messages waiting; Reconnect driven; Forget on this device driven on a throwaway app, back to Welcome (3960508) |
| SV-4 | Unregistered device | decided | D-0208: a desktop never registers |

## 9. Desktop

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| DT-1 | Main window | done | 881bcec; 1200×832, bounds restored after a restart, closing hides it with the menu bar icon on, the Dock reopens it (desk run) |
| DT-2 | Shortcuts | done | fbd5bac; ⌘K ⌘F ⌘N ⇧⌘U ⌘] ⌘[ ⌘1–4 ⌘, ⌘/ driven (`shortcuts.png`) |
| DT-3 | Cheat sheet | done | Grouped Chats / Navigation / Help, keys read in words (`shortcuts.png`) |
| DT-4 | Native menus | done | `desktop/shell.rs`: NSH's menus on macOS, items chosen by the driver, Pop out greyed with no chat. Windows and Linux draw none (D-0248) |
| DT-5 | Tray / menu bar icon | decided | D-0295: macOS menu bar icon with the count, Open / New chat / Quit, driven; Windows `tray-icon` written (04a10c5), never compiled for Windows (VM disk); Linux none |
| DT-6 | Pop-out chat window | done | ed9bc47, 90ec13b; a standalone conversation without Back, Escape leaves it open (`popout.png`, merged app); a message sent from the pop-out reached the peer (desk run, before the chat merge) |
| DT-7 | File drop | open | Built, not driven: "Drop to send to {title}" (`chat/header.rs`) to `rich::send_files`; the driver's `files` goes around `on_drop`. A real drag by hand |
| DT-8 | Desktop settings | done | `desktop-settings.png`; the menu bar switch saved. Open at login reads SMAppService's state; not registered, as that would change the owner's Mac (by hand) |
| DT-9 | Cmd-K palette | done | Empty and with "mara" (`palette.png`), every settings page, a panic on Enter fixed (d1dd324) |
| DT-10 | Desktop notifications | open (needs owner) | D-0294; the app's side driven (a notice's click opened its chat); delivery to Notification Center needs the signed bundle and the person's allow |

## 10. Calls

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| CL-1 | Phases and end lines | done | a24b34c; ringing, connected, Ended (Hangup), declined, missed, busy (calls run) |
| CL-2 | 1:1 and group, voice or video | done | 1:1 voice and video, a group of three, a voice-only group, busy (`call-video.png`, `call-group-grid.png`). Windows and Linux send no video yet (D-0299) |
| CL-3 | Incoming | done | The corner card with Decline / Answer with video / Answer (`call-incoming.png`) |
| CL-4 | Microphone explainer | open | Built, not driven: the microphone was already allowed on this Mac |
| CL-5 | Call surface | done | The panel and the mini player (`call-mini.png`); the narrow return bar in the title band (D-0299) |
| CL-6 | Tiles | done | The peer's video drawn, names, raised hand (`call-video.png`, `call-group-grid.png`); a cropped video keeps its round corners and the speaking ring (`call-grid-corners.png`). Our own camera's frames wait on the privacy prompt; the mic meter not seen |
| CL-7 | Controls | done | Mute (M), Camera, Share, Raise hand, Devices, More, End (`call-group-grid.png`) |
| CL-8 | Notices | done | The lobby ("Mara Ionescu wants to join", D-0299), a raised hand (calls run) |
| CL-9 | Verify this call | done | The Verify sheet (calls run) |
| CL-10 | Participants | done | Admit in the lobby, hand labels (calls run) |
| CL-11 | More | done | The More sheet (calls run) |
| CL-12 | Devices sheet | done | Microphone, camera and speaker pickers (calls run) |
| CL-13 | Screen sharing | open (needs owner) | Built, not driven: the system's picker and the screen-recording prompt need a person |
| CL-14 | Call keys | done | M and ⇧⌘H driven; V and Esc built |
| CL-15 | Call links | done | Made, listed, copied; joined by a guest through the lobby and admitted (calls run); Revoke's confirm not pressed. A guest can't decrypt the admin's media (core) |
| CL-16 | Calls tab | done | All and Missed, a missed call in red (`calls-missed.png`); D-0299's words for unconnected calls |
| CL-17 | Call info | done | History and call info (calls run) |
| CL-18 | New call | done | Contact search and a pasted link (calls run) |
| CL-19 | Media and security | done | Core `calls.rs` and calls-media through the desktop's adapter (D-0281); 1:1 and group media decrypted both ways through the dev backend's LiveKit |
| CL-20 | System call integration | n/a | [phone] CallKit, PushKit, Telecom |
| CL-21 | Speaker / earpiece, mic permission, audio mode | n/a | Phone audio routes; on a desktop the output is CL-12's picker and the permission is CL-4 |

## 11. Notifications and push

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| NT-1 | Rules decided on the device | done | Core `notify.rs` (D-0210); the Dock badge follows the unread count, a notice opens its chat (desk run) |
| NT-2 | Push registration | n/a | None on desktop: the app keeps its own connection |
| NT-3 | iOS NotificationService extension | n/a | iOS only |
| NT-4 | Android wake notification | n/a | Android only |
| NT-5 | Mute expiry every 60 s | open | Built, not driven over time: the core rebuilds every minute; no timed mute was watched lifting |

## 12. Below the screens (engine)

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| BE-1 | Endpoints | done | Core `endpoint.rs`; shown in Server connection (you run) |
| BE-2 | Registration | decided | D-0208: a desktop never registers |
| BE-3 | Plain-word errors | done | The core's words shown as they are ("Only your main phone can share your invite link.", "This server doesn't take payments, so nothing was charged.") |
| BE-4 | HTTP | done | Core `http.rs`; every run |
| BE-5 | Delivery connection | done | Core `delivery.rs`; messages both ways, Reconnect driven |
| BE-6 | Proxy tunnel | open | Core: the tunnel exists, but no API sets a proxy on an existing account (SET-21) |
| BE-7 | The vault | open | Built, not driven under the driver: development runs keep the key in a file (D-0282). The Keychain, DPAPI and Secret Service paths are a check by hand; Linux without a keyring says so (D-0283) |
| BE-8 | Network usage counters | done | Network usage with its Reset (prefs run) |
| BE-9 | Account operations | done | Forget on this device driven (3960508); the rest is the main phone's (D-0297) |
| BE-10 | Devices, invites, GIFs | done | Devices listed and renamed, invites (you, plans runs); GIF search shows its error with no provider on the dev backend |
| BE-11 | Profile | done | Name and about saved live (you run) |
| BE-12 | Avatar | open | Built, not driven: the photo dialog (`cx.prompt_for_paths`) can't be answered under the driver; a group's photo set by a peer was seen (GAP-20) |
| BE-13 | Presence | done | Presence chosen and seen; presence in the conversation header (you, chat runs) |
| BE-14 | Settings sync | done | Read receipts, theme and tone reached the peer (prefs run). By the end the dev backend's records answered 503 |
| BE-15 | Chat state synced | done | List order seen by the peer; pin, archive, mute and favourite through the core's records (chats, prefs runs) |
| BE-16 | Groups follow the account | done | The peers' groups appear on the linked desktop (info run) |
| BE-17 | Username link | done | A chat by exact username (chats run); the link's Copy, QR and Reset built |
| BE-18 | Device linking, passkeys | done (needs owner) | Code and PIN driven; the passkey path needs the signed app's entitlement (D-0298) |
| BE-19 | Supervision | n/a | Between the two phones (D-0108); the desktop only reads its rules |
| BE-20 | Background timers | done | Core `services.rs`: outbox, typing, profile, plan refresh run in every session |
| BE-21 | Crash reports | open | Built, not driven: core `crash.rs` installs a process-wide panic hook, so the app's own panics are caught too; the switch in Privacy. No crash was provoked |
| BE-22 | Alternate app icons | open (needs owner) | Built: applied at launch (b948e3e), synced as `s/app_icon`. Switching needs Plus; dev accounts are free |
| BE-23 | Maps | open | Backend: the dev backend serves no tiles. The map asks `/v1/maps`, with its pin and attribution. One-shot location built for Windows and Linux |
| BE-24 | Sounds | open | Built, not heard: NSH's wav files byte for byte in `assets/sounds`, played through `cpal` (D-0292); the Mac's screen was locked. By hand |
| BE-25 | Voice recorder | open | Built, not driven: `songbird-recorder` needs the microphone prompt and a person |
| BE-26 | Camera | decided | D-0299: AVFoundation for calls on macOS only; D-0300: no scanner; no camera in the composer (D-0304) |
| BE-27 | Platform services | open (needs owner) | Built: vault key stores, Touch ID, passkeys, `~/Pictures`, `sharingNone`. Not driven: Touch ID, passkeys on a signed app, Keychain (D-0282), a real capture. Store purchases: D-0293 |

## 13. The colour scheme

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| CO-1 | theme.json carried byte for byte, generated, drift test | done | `src/design/tokens.rs` generated by `tools/gen-tokens`; `rust_palettes_equal_theme_json` |
| CO-2 | Platform skins | done | Apple on macOS (every screenshot); Adwaita on Linux and Fluent on Windows from the same tokens (`design/look.rs`); Fluent not run |
| CO-3 | High contrast | open | Built, not driven: the high-contrast palettes applied last; not chosen in a run |
| CO-4 | Merge order | done | Light chosen and drawn (prefs run); per-skin values in the drift test |
| CO-5 | Radii per skin | done | Tokens; `rust_numbers_and_themes_equal_the_sources` |
| CO-6 | Type | done | Body 14 on desktop (`BODY_DESKTOP` in `shell/root.rs`); the scale from the tokens |
| CO-7 | Motion | done | The tokens' durations; Reduce motion keeps movement to fades (`prefs/appearance.rs`) |
| CO-8 | Minimum touch target 48 | n/a | A pointer platform: D-0245 sets touch targets for the phones; controls follow NSH's desktop sizes |
| CO-9 | Chat themes x7, wallpapers x9 | open (needs owner) | Wallpapers chosen and drawn (prefs run). A chat's theme on its conversation built, not driven: `set_chat_theme` needs Plus |
| CO-10 | Accessibility | done | Roles, names, states and focus rings through AccessKit, read on macOS and Linux (`linux-atspi-run.log`); status never by colour alone (SET-4's bar). High contrast not driven |

## 14. Icons

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| IC-1 | App icon | done | NSH's `icon-macos.png` in the bundle (bbe3bc3); `desktop_has_every_icon_unchanged` |
| IC-2 | 4 choosable icons | done | The four icons in `assets/icon/`, same test; shown in Appearance with the Plus ones locked (prefs run) |
| IC-3 | In-app glyphs | done | NSH's Lucide glyphs in `assets/icons/`, `design/icon.rs`; every screenshot |

## 15. Today's mocks and gaps

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| GAP-1 | WhatsApp bridge | decided | D-0296, D-0184: the page says it isn't open and why; no mock |
| GAP-2 | Link previews from the URL alone | open | Built, not driven: `link_card` in `chat/bubble.rs` from the core's relay (D-0222); no link was sent in a run |
| GAP-3 | Settings never acted on | done | Each switch names who acts: receipts, typing and nudges the core; low data `calls.set_low_data`; auto-download `autoload.rs` (Wi-Fi column, D-0296); keep archived `services.rs`; save to Pictures the core and `rich/store.rs`; Enter the composer; notifications `notify.rs` and the desktop area |
| GAP-4 | NotificationService doesn't decrypt | n/a | iOS only |
| GAP-5 | Desktop notification Reply / Mark as read | decided | D-0294: Mark as read is real; no Reply (GPUI's notifications take buttons only) |
| GAP-6 | Switch accounts demo | open (needs owner) | No mock: Account says "One account on this device. Using a second account on the same device isn't available yet." (`settings-account.png`). Multi-account is the owner's call |
| GAP-7 | Cloud-drive backups | open (needs owner) | Nextcloud, S3 and encrypted files built; iCloud, Google Drive, OneDrive and Dropbox greyed with the core's reason |
| GAP-8 | Chat themes not Plus-gated | done | D-0225; "Chat themes come with Plus." on a free account (info run) |
| GAP-9 | No language / accent picker | open (needs owner) | The owner's product call |
| GAP-10 | Release token and support keys empty | open (needs owner) | `SHIPPED_SUPPORT_KEY`, `SHIPPED_TOKEN_KEYS`: a release item |
| GAP-11 | Video recording and picking | decided | Videos come from files, paste and drop; no recording on a desktop (D-0304) |
| GAP-12 | iOS extensions simulator-only | n/a | iOS only |
| GAP-13 | Android ConnectionService | n/a | Android only |
| GAP-14 | Stale DESKTOP_GAPS.md | n/a | A document in the frozen `apps/ui`; the desktop's login item is real (D-0295) |
| GAP-15 | Black remote tile after a track ends | open | Built, not driven: calls-media ends the frame stream on TrackUnsubscribed (D-0230); no track was watched ending |
| GAP-16 | Sending events, contacts, location in groups, forwarding, RSVP | done | Event with RSVP, contact, place, forward driven (rich run); core 873addc |
| GAP-17 | Mentions styled only | done | "@ma" offered and picked (`mention.png`); only usernames typed on this device are known (core) |
| GAP-18 | Pinned only a mark | done | The pinned banner and its list (chat run) |
| GAP-19 | Live location tag; no tap on location | done | The place bubble opens its sheet with Open in Maps (rich run); live location isn't offered (the core has none) |
| GAP-20 | Group photo | done | A peer's group photo seen (info run); the app's own pick through the file dialog built (by hand) |
| GAP-21 | Reaction notifications | open | Built, not driven: the core makes the notice (M2); no reaction's notice was watched, and delivery needs the signed bundle |
| GAP-22 | Admins delete others' messages | done | D-0216; seen on the permissions page and used (info run) |
| GAP-23 | Demo-only display | decided | D-0300: no channel directory, Find channels follows by link; videos play in the system's player (D-0304); the HD badge comes from the core |
| GAP-24 | Upload progress ring unused | open | Built, not driven: the ring from `core.uploads()` (D-0219); no upload was caught in flight |
| GAP-25 | Starred rows can't be pressed | done | Starred rows open their message (info and prefs runs) |
| GAP-26 | Fixed 48 emoji, no formatting, no row swipes | done | The full set from the `emojis` crate (D-0292) in the picker's Emoji tab, "grinning face" inserted (90ec13b); rows have the right-click and keyboard menu |

## 16. Messaging

| ID | Short name | Status | Evidence / reason |
|---|---|---|---|
| MSG-1 | Open a chat | done | 6a7f839; `conversation.png` |
| MSG-2 | Songbird links open in the app | open | Built, not driven: no Songbird link was pressed in a message |
| MSG-3 | Header | done | Presence, typing, "2 people", Blocked, the timer mark (`mention.png`) |
| MSG-4 | More menu | done | Mute and unmute, the timer, a nudge, Block, the Report sheet (chat run). Clear chat built, not driven |
| MSG-5 | Search in chat | done | "1 of 11", Older and Newer, loading older pages to reach a match (chat run) |
| MSG-6 | Message list | done | Day labels, runs, group names and avatars, paged to the start of 140 messages (`message-menu.png`) |
| MSG-7 | System notices | done | The encryption notice, "added you" (`mention.png`), timer lines |
| MSG-8 | Nudge line and shake | done | Nudge lines (chat run); the shake by hand |
| MSG-9 | Swipe right to reply | n/a | [phone] |
| MSG-10 | Typing indicator | done | Chat run |
| MSG-11 | Jump to latest | done | With the unseen count (chat run) |
| MSG-12 | Jump to a message with a flash | done | From a quote and a search hit (chat run) |
| MSG-13 | Backdrop and chat scene | open | Built, not driven: `chat/ink.rs` tints the canvas with the wallpaper; no chat was opened with one set |
| MSG-14 | Drop files into the chat | open | As DT-7 |
| MSG-15 | Keys (Escape, Up) | done | Escape closes the topmost layer; Up edits the last text (chat run) |
| MSG-16 | Message menu | done | Right click and the keyboard; the reaction row on top (`message-menu.png`) |
| MSG-17 | Hover tooltip and actions button | done | The ⌄ button (`album.png`); the time tip kept off the menu (fa0e693). The tip with a real pointer by hand |
| MSG-18 | Decorations | done | Forwarded, reply quote, star, pin and Edited marks (`selection.png`, `viewer-reply.png`) |
| MSG-19 | Reaction chips | done | `selection.png` |
| MSG-20 | Quick reactions | done | The six default slots and "+" (`message-menu.png`) |
| MSG-21 | Receipts | done | Sent and Delivered under the latest message (`conversation.png`); Retry built, not driven |
| MSG-22 | Actions | done | Reply, copy, forward, star, pin, edit (Edited), info (chat run) |
| MSG-23 | Multi-select | done | "3 selected" with Star, Copy, Forward, Delete (`selection.png`) |
| MSG-24 | Forward sheet | done | Chat run |
| MSG-25 | Delete sheet | done | For me and for everyone; "You deleted this message" (`selection.png`) |
| MSG-26 | Message info | done | Facts as text (chat run) |
| MSG-27 | Text formatting and links | done | `*bold*` and `_soft_` drawn (`conversation.png`), `@name` styled |
| MSG-28 | Link preview card | open | As GAP-2 |
| MSG-29 | Photo | done | 70a1805; a photo with its caption (`album.png`, `message-kinds.png`). Album photos stayed blurred in the last run (download not finished): check by hand |
| MSG-30 | Video | open | Built, not driven: duration and size read from the MP4, no poster, the system's player (D-0304); no video was sent |
| MSG-31 | Album | done | A 2×2 grid with "+1", the other items without rows (`album.png`, 90ec13b) |
| MSG-32 | Voice note | done | Play, pause, speed, played (`message-kinds.png`); not heard (screen locked) |
| MSG-33 | File | done | The card (`message-kinds.png`); Save and Save as dialogs not driven |
| MSG-34 | Poll | done | Votes and results (rich run) |
| MSG-35 | Event | done | RSVP (rich run) |
| MSG-36 | Shared contact | done | Save, then Saved (`message-kinds.png`, rich run) |
| MSG-37 | Location | done | The card with pin and attribution (`message-kinds.png`); no tiles on the dev backend (MSG-98) |
| MSG-38 | Sticker | done | Rich run; sound stickers built |
| MSG-39 | View once | done | Opened once, then gone (rich run) |
| MSG-40 | Call record | done | The chat's calls from the call history, placed by time among the messages: missed in red with "Tap to call back", outgoing on this side with its length, Call back starting a call Mara answered (`call-rows.png`, narrow too) |
| MSG-41 | Deleted | done | `selection.png` |
| MSG-42 | Input capsule | done | Attach, the field, emoji, Send and mic trading places (`conversation.png`, `album.png`) |
| MSG-43 | Drafts, typing, kept text | done | `core.set_draft` after a pause and on leaving; "Draft: …" in the list (`mention.png`); typing sent |
| MSG-44 | Reply or Edit bar | done | `viewer-reply.png`; the edit bar (chat run) |
| MSG-45 | Emoji sheet | done | The picker's Emoji tab inserts into the draft (90ec13b, lead run) |
| MSG-46 | Voice recording | open | Built, not driven: the recorder needs the microphone prompt (BE-25) |
| MSG-47 | Bars replacing the composer | decided | The request bar driven; the blocked bar says to unblock on the phone (D-0297, D-0301); announcement-only and channel bars built, not driven |
| MSG-48 | Attach sheet | done | The popover (`attach.png`) |
| MSG-49 | Photos | done | Staging, HD, an album (rich run); the system's dialog by hand |
| MSG-50 | Camera | decided | No camera in the desktop composer (D-0304) |
| MSG-51 | View once | done | In staging (rich run) |
| MSG-52 | Document | decided | The limit is the core's 100 MB, not 256 MB, said plainly (D-0305) |
| MSG-53 | Location picker | done | Typed coordinates sent (rich run); "Use my location" on Windows and Linux only |
| MSG-54 | Contact | done | Sent (rich run) |
| MSG-55 | Poll creator | done | Sent (rich run) |
| MSG-56 | Event creator | done | Sent (rich run) |
| MSG-57 | Stickers sheet | done | Stickers and GIFs tabs; GIFs show their error with no provider on the dev backend (rich run) |
| MSG-58 | WhatsApp hides Poll and Event | decided | D-0296: no WhatsApp chats exist |
| MSG-59 | Disappearing messages | done | The timer, its notice and mark in the sheet's words (16b13ac, chat run) |
| MSG-60 | Nudge | done | The system's alert pressed through the driver (chat run) |
| MSG-61 | Contact info identity | done | 0d449ff; info run |
| MSG-62 | Media, links and docs | done | A link in the shelf (info run) |
| MSG-63 | Save to contacts, starred, mute | done | Info run |
| MSG-64 | Theme and chat scene | done | The theme list (Plus refusal, GAP-8), scene cleared (info run) |
| MSG-65 | Disappearing, lock, encryption, groups in common | done | `group-info.png`; info run |
| MSG-66 | Danger zone | done | Clear, Block (read-only Unblock, D-0297), Report (failure said, D-0291) (info run); export by hand |
| MSG-67 | Chat list header | done | New chat and More in one capsule (`chat-list.png`) |
| MSG-68 | Search | done | Chats, Messages with the match highlighted, Contacts (chats run) |
| MSG-69 | Unread toggle and lists capsule | done | `requests.png` |
| MSG-70 | Pinned people | done | `chat-list.png` |
| MSG-71 | Needs a reply | done | Needs a reply, then Recent (`requests.png`) |
| MSG-72 | Requests, empty states, footer rows | done | "1 message request", Archived · 1 (`requests.png`, `chat-list.png`) |
| MSG-73 | Chat row | done | Unread, counts, muted, timer, Draft, typing (`requests.png`, `mention.png`) |
| MSG-74 | Row menu | done | Pin, mute with durations, archive, favourite, add to list; Lock without a passcode says "Set an app passcode first" (`chat-list.png`); Block and Delete confirms not pressed |
| MSG-75 | Synced chat state | done | Through the core's records (BE-15) |
| MSG-76 | Archived page | done | Archived, back from it (chats run) |
| MSG-77 | Message requests page | done | Accept moved it to the inbox (`requests.png`) |
| MSG-78 | Locked chats page | open | Built, not driven: opening a locked chat with the passcode (`lock::confirm`); "Set an app passcode first" seen |
| MSG-79 | Chat lists page | done | Chats run |
| MSG-80 | New chat | decided | D-0300: "Copy your link" instead of Scan QR; a chat by username driven |
| MSG-81 | Broadcast lists | done | As SET-18 |
| MSG-82 | Spaces tab | done | `space-home.png` |
| MSG-83 | New group | done | "Weekend hike" with members, details and 24 h timer (chats run) |
| MSG-84 | Group info | done | `group-info.png` |
| MSG-85 | Members and member sheet | done | Make admin, remove, both ways (info run) |
| MSG-86 | Exit group, Report group | done | Exited (info run) |
| MSG-87 | Roles and permissions | done | As owner and as member, read-only for members (info run) |
| MSG-88 | Invite link page | done | The link turned off (info run); `revoke_link` writes "" (core) |
| MSG-89 | Join requests and change log | done | Info run; requesters nameless (core) |
| MSG-90 | Space home | done | `space-home.png`; Leave space built, not driven |
| MSG-91 | Channels | decided | D-0300: follow by link, no directory; a wrong and a real link driven |
| MSG-92 | Media viewer | done | "N of M", zoom, star, forward, Reply, Escape (`viewer.png`, `viewer-reply.png`); Save and Delete not driven |
| MSG-93 | Auto-save and auto-download | open | Built, not driven: SaveToPhotos into `~/Pictures` (`rich/store.rs`) |
| MSG-94 | Stickers and packs | done | The packs page (rich run); a real install by hand |
| MSG-95 | Notification rules in full | open (needs owner) | Core `notify.rs` (D-0210); one notice per chat by tag, an album's chirp once (2d826df). Delivery and silence checked by hand on the signed app |
| MSG-96 | Badge, permission, tone, open on press | done | The Dock badge 1 → 0, a notice opening its chat (desk run); the tone through the settings' cpal player on all three systems (D-0292); not heard |
| MSG-97 | Screen cover text | n/a | iOS's recorded-screen cover; the desktop blocks capture instead (LK-4) |
| MSG-98 | Map view | open | Backend: the dev backend serves no tiles; the map from `/v1/maps` is built (`rich/map.rs`) |
| MSG-99 | WhatsApp chats | decided | D-0296, D-0184 |

## Decisions

Recorded in M5, newest first:

- D-0305 — The desktop sends files of up to 100 MB, as the phones do
- D-0304 — The desktop composer has no camera
- D-0303 — A label on Linux is named by its value too
- D-0302 — The desktop links GIO for libwebrtc on Linux
- D-0301 — The desktop's conversation: no Unblock, the unread divider, and system alerts
- D-0300 — What the desktop's chat list leaves out, and how it reaches channels
- D-0299 — Calls on the desktop: tones, history words, the camera and the lobby
- D-0298 — A linked desktop's backups, recovery key and passkey link
- D-0297 — What a linked desktop shows but can't change
- D-0296 — The You list's shape and how settings are changed on the desktop
- D-0295 — The desktop's menu bar icon, tray and closing the window
- D-0294 — Notifications on the desktop: the system's, from the bundle, without Reply
- D-0293 — Buying and sharing on the desktop
- D-0292 — Sounds, voice notes and emoji on the desktop
- D-0291 — Small desktop rules the areas share
- D-0290 — libwebrtc for arm64 Linux and arm64 Windows is pinned beside the others
- D-0289 — The macOS bundle is made by a script from NSH's manifest, unsigned
- D-0288 — The desktop's link flags and macOS crates
- D-0287 — Development builds of the desktop carry no debug information for dependencies
- D-0286 — The desktop decodes and scales pictures with the `image` crate
- D-0285 — A development driver runs the desktop app from a script
- D-0284 — How the best of both designs (D-0248) lands on the desktop
- D-0283 — On Linux with no Secret Service, the vault key is the user's own file, and the app says so
- D-0282 — Development builds may keep the vault key in a file
- D-0281 — The desktop keeps its own copy of the call media adapter, for now
- D-0280 — The desktop app's shape: one core on the main thread, areas behind small contracts
