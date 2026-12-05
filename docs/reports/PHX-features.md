# PHX — Every feature of today's app: the parity checklist

- Date: 2026-12-05
- Why: the owner's condition on `PHX-plan.md` (D-0190): "dont miss any feature we implemented
  to this day".
- Source: `apps/ui`, its backend and the platform crates, as of `verify-checklist` at `beb237e`.
  Three surveys read every file: screens and messaging; settings, account and calls; backend
  and platform code.
- How it is used:
  - Every line has an ID.
  - Each platform's milestone report (`PHX-M3.md` iOS, `PHX-M4.md` Android, `PHX-M5.md`
    desktop) lists every ID as done, not applicable to that platform (with the reason), or
    dropped by the owner in writing.
  - A platform reaches parity only when no ID is left open.
  - Tags: **[phone]** and **[desktop]** say where a feature exists today; untagged means
    everywhere. Each platform's own variant (Material tab bar, Fluent pill, …) belongs to the
    UI that replaces it.
- **Look:** the colours and icons are kept exactly (sections 13 and 14).
- **Today's mocks** are listed apart (section 15). They are **not** carried over as mocks: the
  native apps implement them for real or the owner drops them (the no-mocks rule).

## 1. Shell and navigation

- SH-1 Onboarding until onboarded; then the phone shell or, when wide, the desktop shell
  (`lib.rs:156`). Wide means a window of at least 760pt on desktop, 900pt on phone or tablet.
- SH-2 Layers over everything, in order: jump-to palette, lock screen, privacy cover, call
  layer, toasts. Screen readers skip the app while it is locked.
- SH-3 One push stack, keyed so a double tap never pushes the same page twice. Tapping the
  current tab again pops to its root (`nav.rs:44`, `shell.rs:110`).
- SH-4 Info pane (third column) for chat info and info routes:
  - the same key toggles it;
  - it folds onto the stack when the window is too narrow;
  - its header closes it instead of going back (`nav.rs:93-146`).
- SH-5 Tabs: Chats, Calls, Spaces, You, kept mounted so each keeps its scroll. The Chats
  unread badge shows "999+" past 999. iOS uses the system tab bar with SF Symbols.
- SH-6 [desktop] Floating panes on a canvas (`shell.rs:775`):
  - list 340pt, conversation (its own stack), info 320pt when there is room;
  - a destination bar with a sliding indicator (it jumps with reduced motion), the You item
    showing the avatar, and tooltips;
  - tab panels cross-fade;
  - picking a destination pops the conversation stack; opening a chat from another tab
    switches to Chats; changing chat or tab closes the info pane.
- SH-7 [desktop] Empty-pane states: "Songbird for desktop", "Choose a call…", "Choose a space
  or a channel.", "Choose a setting."
- SH-8 [desktop] macOS hidden title bar, the traffic lights inset, a window-drag band.
- SH-9 Chats tab header, the offline banner, the account-standing banner, search ("Search
  chats and messages") with an unread toggle, the lists capsule.
- SH-10 A one-time dismissible announcement card ("Songbird for desktop is here")
  (`plans/mod.rs:792`).
- SH-11 Spaces tab with "New space".
- SH-12 Accessibility announcements on phase changes and actions throughout.

## 2. You tab and settings

- SET-1 You tab:
  - header with a "My QR code" button;
  - profile card: avatar, name, about, "emoji line · until…" status, @username;
  - presence pills Online / Away / Busy / Invisible, each with its own shape (Invisible shows
    a toast);
  - "Set a status";
  - the "What Songbird can see" call-out;
  - footer "Songbird {version} · Made in the EU".
- SET-2 Search settings: titles and keywords, every word must match, "No settings found"
  (`ext_settings.rs:241`). Search-only deep links: Read receipts, Last seen, Blocked contacts,
  App lock, Default timer, Theme, Wallpaper, Ringtone, Two-step PIN, Crash reports, Chat backup,
  Keyboard shortcuts, Server connection.
- SET-3 The row groups, in today's order (`settings/mod.rs:591-643`):
  - Account, Privacy, Chats, Appearance, Notifications, Storage and data;
  - Contacts, Linked devices, Lists, Broadcast lists, Starred;
  - Presence and nudges, Parental controls, Proxy, WhatsApp chats;
  - Subscription (showing the plan name), Help, Invite a friend, Server connection;
  - [desktop] Desktop, Keyboard shortcuts.
- SET-4 [desktop] The selected row gets a wash and a 3pt leading bar; top-level pages replace
  the detail pane.
- SET-5 Profile (`profile.rs:21`):
  - avatar with a picker, encrypted on device;
  - name, at most 25 characters, saved live, empty name refused;
  - about, at most 139 characters;
  - the status row;
  - username with Save and format checks, claimed on the server;
  - username link card: QR, Copy, Reset with confirm;
  - links: list with remove, and "Add a link" (needs a dot, no spaces, more than 3
    characters).
- SET-6 Status sheet:
  - text, at most 60 characters;
  - 8 emoji choices: 💬📅💼🏠🚗🎧🌴🤒;
  - 5 suggestions: In a meeting, At work, Commuting, On holiday, Off sick;
  - "Clear after": 30 min / 1 h / 4 h / Today / This week / Don't clear, with an "Until …"
    preview;
  - Set or Clear; it clears itself on its real expiry.
- SET-7 Account:
  - security notifications;
  - two-step PIN and passkeys (both open Account security);
  - linked devices;
  - "Invites: N left";
  - Request account info: the GDPR export, saved as `songbird-account-report.json`;
  - "Delete if I'm away": 6 / 12 / 24 months, server-enforced;
  - Delete my account.
- SET-8 Account security (`devices/account.rs:14`):
  - username and its link (Copy, Reset);
  - two-step PIN: 6–12 digits typed twice, set, clear and change;
  - passkeys: list, remove, "Add a passkey" with "Waiting for your device…";
  - "Using now" / "One account on this device";
  - phone number "Not needed";
  - account report states;
  - delete account by typing your username.
- SET-9 Privacy (`privacy.rs:20`):
  - audience pages (My contacts / Nobody) for last seen and online (online can be "Same as
    last seen", with the Invisible banner), profile photo, about and status;
  - read receipts; typing indicators;
  - groups: Everyone / My contacts / Nobody, server-enforced;
  - message requests: Everyone / Nobody, server-enforced;
  - find me by username, server-enforced;
  - default timer: Off / 24 h / 7 days / 4 weeks;
  - blocked contacts: Unblock, "Block someone" picker, empty state;
  - on this device: App lock, Block screenshots, [phone] Hide content in app switcher, Link
    previews;
  - advanced: IP address in calls, crash reports (off by default), Proxy;
  - server-enforced settings roll back with a message when the server refuses.
- SET-10 App lock settings:
  - the passcode toggle;
  - "Unlock with Face ID / Touch ID / fingerprint / Windows Hello", only with a biometric, and
    turning it on needs a match;
  - lock after: Immediately / 1 minute / 1 hour;
  - note: calls still ring while locked.
- SET-11 Privacy centre (`centre.rs:120`):
  - "Servers can see" (10 items) and "never sees" (10 items), with "Read the details";
  - 5 topic cards with "Learn more": Backups (with its action), Phone backups, Notifications
    (with its action), No ads, Where your data lives (Germany, Finland).
- SET-12 Chats settings (`chats.rs:34`):
  - wallpaper preview and 9 swatches: Default, Coral, Amber, Meadow, Lagoon, Sky, Iris,
    Orchid, Rose (avatar hues 1–8 at 22% over `chat-bg`);
  - animations;
  - 6 default reaction slots, each picked from 32 emoji;
  - Enter is send; Keep chats archived; Save to photos (Pictures folder on desktop); Play sound
    stickers;
  - stickers and packs;
  - chat backup; [phone] transfer chats;
  - export chat (`songbird-chat.txt`);
  - archive all, clear all.
- SET-13 Appearance:
  - theme: System / Light / Dark / High contrast, each with a description;
  - app icon (not on Linux): 4 icons, all but the main one Plus-only, with a lock badge and a
    toast that opens Subscription, and a failure toast;
  - text size and reduce motion follow the device (informational rows).
- SET-14 Notifications:
  - messages, groups and calls: show, reactions, tone or ringtone;
  - play sounds; hide sender and message;
  - "Good to know" notes;
  - tone pages that preview each sound: 6 ringtones (Songbird, Dawn chorus, Robin, Wren,
    Skylark, Nightingale) and 5 message tones (Chirp, Tweet, Flutter, Pip, None).
- SET-15 Storage and data:
  - manage storage: total, per chat largest first, multi-select delete with Select all, "Freed
    X";
  - network usage for Messages / Media / Calls, with Reset;
  - use less data for calls (the call screen shows "Using less data");
  - auto-download: Photos / Audio / Videos / Documents × Wi-Fi / Mobile or Metered;
  - upload quality: Standard / HD.
- SET-16 Contacts: A–Z, search, group filter; add and edit (name, optional username, private
  notes, groups); delete; encrypted and synced (`contacts.rs:60`).
- SET-17 Lists: Family, Work, Friends by default; counts; reorder; rename; delete; create (at
  most 24 characters, no duplicates).
- SET-18 Broadcast lists: banner; send to a list ("Sent to N; K haven't saved you"); delete;
  new list (name, at least 2 people).
- SET-19 Starred messages: by chat, newest first; opens the chat; empty state.
- SET-20 Presence and nudges: presence choice; allow nudges; per-person nudges off, with an
  Allow button and a picker.
- SET-21 Proxy: status card, "Use proxy", proxy link with validation, Connect, an explanation.
- SET-22 WhatsApp chats: opt-in flow, linked status, "What Meta can see", Unlink. Today this is
  demo-only (section 15).

## 3. Onboarding

- ON-1 Frame:
  - full screen on phones, a 440pt card on desktop;
  - the Back slot is kept even when hidden;
  - 6-segment progress;
  - steps slide in from the direction you came;
  - Escape goes back;
  - Back is blocked on Welcome, Creating, Claim and Profile;
  - drafts survive Back.
- ON-2 Welcome: feather logo; 3 promise pages ("Talk freely." / "Only you and the people you
  talk to…" / "Free. No ads. No tracking."); "Get started" or "I already have an account".
- ON-3 Invite code: 24 characters in groups of 4, paste allowed, an error until edited, "Don't
  have a code?".
- ON-4 Username: live checks (3–32 characters, starts with a letter, allowed characters, no
  double or trailing dot); "There's no search".
- ON-5 Creating: spinner with busy text; registration with Argon2id proof of work; username
  claim. A refused invite goes back to Invite, other errors to Username, a taken name to Claim.
- ON-6 Claim username: suggestion chips, no way back.
- ON-7 Profile: name (at most 60 characters) with a live initials avatar, optional photo,
  privacy banner.
- ON-8 Recovery key: shown in blocks; Copy; "Save printable sheet"
  (`songbird-recovery-key.txt`); type the last 4 characters to continue.
- ON-9 Backup offer: "Set up backups" (the inline wizard, key step skipped) or "Later".
- ON-10 Notifications permission: granted, denied, unavailable or default notes; "Not now".
- ON-11 "Who do you want to talk to?": share an invite link (7 days), scan a friend's QR,
  create a group and share its link; "Start chatting".
- ON-12 Welcome back: restore from a backup / link to another device / lost recovery key.
- ON-13 Restore: the key; on failure, "Start without a backup".
- ON-14 Link this device:
  - a QR link code with 3 steps and a provisioning channel;
  - the two-step PIN (6–12 digits, masked) with a wrong-PIN error, or "Use a passkey instead";
  - "Show a new code"; an already-registered error;
  - "Linked", then Continue.
- ON-15 Lost key: explanation; link, or start a new account.

## 4. Devices, safety numbers, supervision

- DEV-1 Linked devices:
  - hero;
  - "Link a device", disabled at 4 devices with a note;
  - list with phone, tablet and laptop icons, "This device", active now or last active,
    refreshed from the server.
- DEV-2 Link sheet: the camera accepts only `SONGBIRD:LINK:` codes; a confirm screen warning
  that the device will read and send all messages; the PIN note; Link device.
- DEV-3 Device sheet: rename (at most 40 characters); log out with confirm.
- DEV-4 Safety number:
  - both avatars;
  - 60 digits in groups; QR;
  - scan: match ("Mark as verified?") or mismatch;
  - Copy; Mark as verified;
  - the key-changed banner and "Accept the new safety number";
  - Learn more.
- DEV-5 QR schemes `LINK`, `SAFETY`, `SUPERVISE`, `CHILD`, `POLICY`, `APPROVE`, parsed
  strictly (`devices/codes.rs`).
- DEV-6 Parental controls, parent side:
  - supervise a child: show code → scan the child's code → compare 6 digits;
  - the child's age (6–17) gives an end date from age and country;
  - rules: who can message (approved contacts only / contacts and requests I approve), group
    invites need approval, block calls from non-contacts, discoverable, allow nudges, quiet
    hours (Off / 21–07 / 22–07);
  - Unlink;
  - "Approve a contact": scan, then an 8-digit code;
  - "Preview what your child sees", with signature checks.
- DEV-7 Parental controls, child side: scan the parent's code → age → show my code → scan the
  rules → compare digits → install → "Rules that apply to you"; "Ask your parent" (a QR and an
  8-digit field, then "Approve and message").
- DEV-8 Rules enforced on the child's phone:
  - new contacts need the in-person approval code;
  - calls only from contacts;
  - nudges off;
  - quiet hours;
  - the policy is refreshed 60 s after start, then every 30 min (`backend/rules.rs`).

## 5. Backups and transfer

- BK-1 Backups off: call-out and "Set up backups".
- BK-2 Backups on:
  - status card: destination, last backup, size, frequency, media, second destination;
  - progress bar;
  - problem banners: storage full, signed out, other, each with its fix;
  - "Back up now".
- BK-3 Destinations: Songbird servers, encrypted file, Nextcloud/WebDAV (URL, user, app
  password), S3 (endpoint, bucket, key, secret, region); a second destination. iCloud Drive,
  Google Drive, OneDrive and Dropbox say "Coming soon" with a reason (section 15).
- BK-4 Options: include photos and videos; Daily / Weekly / Monthly; turn off (deletes the
  remote backup).
- BK-5 Wizard: Why → Where → confirm key (last 4) → How often and media → Turn on → Done.
- BK-6 Restore: 64-character key, auto-formatted, with typo detection; stages Finding →
  Decrypting → Restored N messages, with progress; "N messages in M chats"; failure "nothing
  was restored".
- BK-7 [phone] Phone-to-phone transfer over local Wi-Fi:
  - old phone or new phone;
  - scan or paste a `songbird-transfer:` code;
  - compare 6 digits;
  - "x of y messages";
  - the new phone becomes the main one.
- BK-8 Below the screens: recovery key; scheduler (60 s after start, then every 10 min); vault
  day passes, blinded and fetched ahead; snapshot, apply, import; account recovery
  (`backend/backup.rs`).

## 6. Plans, invites, help, support

- PL-1 Subscription page:
  - current plan ("renews on…" or "Ends on…");
  - Monthly / Yearly;
  - Plus and Family cards;
  - "Security features are always free";
  - Restore purchases, Manage subscription, Family;
  - a provider footnote (App Store, Google Play, or the EU payment provider).
- PL-2 Catalogue:
  - Free: 5 devices, 2 GB;
  - Plus: €2.99 a month or €29.99 a year; 10 devices, 4 GB, app icons, chat themes, priority
    support;
  - Family: €4.99 a month or €49.99 a year, Plus for 6 people.
- PL-3 Paywall sheet ("Not now" the same size as the offer); purchase sheet (the store sheet,
  or the browser checkout through Mollie on desktop).
- PL-4 Manage subscription: plan, billing, renewal; Cancel (confirm) / Keep.
- PL-5 Family: "N of 6"; members pending or joined; copy a seat link; remove; invite; join with
  a link; leave.
- PL-6 Below the screens: entitlement; store purchase and restore (StoreKit 2, Play Billing);
  anonymous tokens (redeem, renew, kept); Family seats (`backend/plans.rs`).
- PL-7 Invites: left and joined counts; invite with your link; codes (monospace, used or
  unused, Copy, Share).
- PL-8 Invite a friend: avatar, QR of the personal link, Copy, Share, "N invites left".
- PL-9 Help: search (title, summary, body); 10 articles (can-see, backups, safety-numbers,
  from-whatsapp, linking, disappearing, invites, plans, notifications, delete-account); "Was
  this helpful?", with No offering Contact us.
- PL-10 Contact us:
  - topics: Account, Messages, Calls, Billing, Something else;
  - a message of at least 10 characters;
  - "About my account" (anonymous when off);
  - "Include redacted logs" with a preview;
  - the reply-time note;
  - sent as a sealed ticket.
- PL-11 Support logs: the scrubbed log (email, phone, @user, IP and hex ids replaced). The app
  log is in memory only, 24 h, at most 2,000 lines.
- PL-12 Service status, Replay welcome, version and licences (12 licences).
- PL-13 Account standing: a banner for Limited or Suspended, "What this means", and the status
  page with an appeal form.

## 7. App lock and privacy cover

- LK-1 Locks at launch; locks again on return after the delay, measured on the wall clock and
  the monotonic clock (a clock moved backwards locks too).
- LK-2 Lock screen:
  - fades in;
  - 6 digits, sent when full;
  - wrong-attempt error;
  - back-off: 5 free tries, then 30 s doubling, persisted across restarts;
  - the biometric prompt after 250 ms, and a "Use Face ID…" button;
  - calls still ring above it.
- LK-3 Set a passcode (6 digits typed twice); turning it off needs the current passcode. The
  passcode is stored as PBKDF2-SHA256 with 600k rounds and checked in constant time.
- LK-4 Privacy cover:
  - [phone] blank while not in front ("Hide content in app switcher");
  - iOS: also while the screen is recorded, with Block screenshots;
  - screenshot blocking: Android `FLAG_SECURE` and hidden in recents, macOS `sharingNone`,
    Windows `WDA_EXCLUDEFROMCAPTURE`.

## 8. Server connection

- SV-1 Status banner: Not connected / Connecting / Connected / Retrying / Refused (code), plus
  problem and busy banners.
- SV-2 Advanced: server address and TLS name, delivery address and name, payments address;
  Save.
- SV-3 Registered device: account, device, username, messages waiting; Reconnect; Show devices;
  "Forget on this device"; the device list (Main / This device / Waiting for approval) with log
  out.
- SV-4 Unregistered device: invite code (optional), username, "Register this device".

## 9. Desktop

- DT-1 [desktop] Main window 1200×832, restoring its bounds. Closing hides it to the tray when
  the tray icon shows; clicking the Dock icon reopens it.
- DT-2 [desktop] Shortcuts:
  - ⌘K jump to; ⌘F search; ⌘N new chat; ⌘⇧U mark as read;
  - ⌘] / ⌘[ and Ctrl+Tab / Ctrl+Shift+Tab next or previous chat (wrapping);
  - ⌘1–4 tabs; ⌘, settings; ⌘/ shortcuts;
  - the cheat sheet also lists Esc, Enter, Shift+Enter.
- DT-3 [desktop] Cheat sheet grouped as Chats / Navigation / Help, with platform key glyphs.
- DT-4 [desktop] Native menus: the macOS app menu, File, Edit, View, Chat, Window, Help, with
  the items as today (`desktop/mod.rs:289`).
- DT-5 [desktop] Tray / menu bar icon: unread count as its title; tooltip; Open, New chat,
  Quit.
- DT-6 [desktop] Pop-out chat window, 420×640; a second open focuses it.
- DT-7 [desktop] File drop: "Drop to send to {title}", 256 MB limit.
- DT-8 [desktop] Desktop settings: open at login (a real login item), show in the menu bar or
  tray, the shortcuts row.
- DT-9 [desktop] ⌘K palette:
  - chats, spaces, people and actions, matched ignoring case and diacritics, ranked;
  - Recent and Actions when empty;
  - every settings page;
  - "Start a new chat with “q”".
- DT-10 [desktop] Desktop notifications under the same on-device rules (section 11).

## 10. Calls

- CL-1 Phases: Permission, Calling, Ringing, Incoming, Lobby, Connecting, Connected, Ended,
  with the end reasons' status lines.
- CL-2 1:1 and group, voice or video. A group voice call is audio-only (no camera or share).
  "You're already in a call". Busy when in a call. Rules block unknown callers.
- CL-3 Incoming:
  - phone: full screen, Decline / Accept;
  - desktop: a corner card with Decline / Answer with video / Answer;
  - "Group call · End-to-end encrypted".
- CL-4 [desktop] Microphone explainer before the first call; a denied state with
  instructions.
- CL-5 Call surface:
  - phone: full screen, minimising to a "Tap to return to call" bar;
  - desktop: a panel minimising to a 320pt mini player;
  - top bar: minimise, title, "End-to-end encrypted" (opens Verify), the Grid / Speaker
    toggle, participants.
- CL-6 Tiles: name, muted, raised hand, speaking ring, "Can't decrypt"; self view with flip
  camera; mic level meter.
- CL-7 Controls:
  - wide: Mute, Camera, Share, Raise hand, Devices, More, End;
  - phone: Speaker, Camera, Mute, More, End.
- CL-8 Notices: screen sharing with Stop; lobby "N waiting" with Deny / Admit / Review; "X
  raised a hand"; "Using less data".
- CL-9 Verify this call: 4 emoji and words from a 64-symbol table, new for each call.
- CL-10 Participants: waiting (Admit / Deny), hand and muted labels.
- CL-11 More: switch voice ↔ video, Verify, Share / Stop sharing, hand, view, participants,
  devices.
- CL-12 Devices sheet: microphone, camera and speaker pickers.
- CL-13 Screen sharing: entire screen or window on desktop; the system capture on phones
  (ReplayKit extension, MediaProjection service).
- CL-14 [desktop] Call keys: M mute, V camera, Esc minimise, ⇧⌘H hang up.
- CL-15 Call links:
  - create (name, "Admins admit people");
  - Copy or Join;
  - the lobby, polled every 3 s, with admit;
  - opened from anywhere (`open_songbird_link`);
  - revoke.
- CL-16 Calls tab:
  - All / Missed;
  - "Create call link" and the call links section;
  - recent rows: avatar, "Group" tag, direction (Missed, Couldn't connect, Declined, Incoming,
    No answer, Outgoing; misses in red), time · duration, call back;
  - empty states; the encrypted-history note.
- CL-17 Call info: voice, video and message buttons; that day's calls.
- CL-18 New call: contact search with voice and video per contact; join a pasted link; new call
  link.
- CL-19 Media and security below the screens:
  - E2EE per sender (AES-GCM, 16 keys) with the epoch switch;
  - "can't decrypt" after 25 frames;
  - VP8 with simulcast on the camera, DTX, RED;
  - desktop share at 15 fps, phone share at 1280×720;
  - data topics HELLO, HAND, CARD, KEY, LINK_NAME;
  - the hello verification;
  - the group ring cancelled when the caller leaves (D-0189);
  - traffic counted into network usage.
- CL-20 [phone] iOS CallKit and PushKit: a call reported for each VoIP push, named when the
  offer comes, answer / end / mute from the system screen, ended when no offer comes. New in
  PHX: answering on a locked phone (D-0190).
- CL-21 Speaker / earpiece route, microphone permission, call audio mode.

## 11. Notifications and push

- NT-1 Decided on the device: muted chats and the open chat don't notify; calls ring even in
  muted chats; quiet hours; per-tone sounds; the badge is the unread count; permission asked
  once; tapping opens the chat (`features/notify.rs`).
- NT-2 Push registration (`PUT /v1/push`): APNs and PushKit tokens on iOS, UnifiedPush Web Push
  on Android; none on desktop.
- NT-3 iOS NotificationService extension (generic "New message", sound from the App Group
  preferences, thread `songbird`) and the NotifyRules package with its tests.
- NT-4 Android: a generic wake notification when not in front. New in PHX: the `CallStyle`
  ring (D-0190).
- NT-5 Mute expiry checked every 60 s.

## 12. Below the screens (engine-level capabilities)

- BE-1 Endpoints, built in or set in Server connection.
- BE-2 Registration: challenge, Argon2id proof of work, Ed25519 keys, invite, username claim.
- BE-3 Error messages in plain words (`explain`).
- BE-4 HTTP:
  - a deadline of 20 s plus the body's time at 32 KiB/s;
  - an unsigned GET repeated once on timeout; signed reads re-signed and retried;
  - nothing cached.
- BE-5 Delivery connection:
  - signed with the device key;
  - TLS, or TLS through the proxy; plain TCP only to loopback;
  - reconnects on route changes, and 20 s after a delivery that couldn't be stored.
- BE-6 Proxy tunnel for Songbird's own hosts, with no direct fallback. User-chosen backup
  destinations are reached directly.
- BE-7 The vault: device secrets under AES-256-GCM with the platform-held key; plaintext
  values migrated on first read; Linux without a keyring flagged.
- BE-8 Network usage counters (Messages / Media / Calls).
- BE-9 Account: wipe local data, forget the device, delete the account, data export,
  server-enforced settings, the account PIN.
- BE-10 Devices: list, rename, remove; invites (allowance, create); GIF search and trending
  through the privacy proxy.
- BE-11 Profile:
  - encrypted name, about, status with emoji and expiry;
  - the key rotates when an audience narrows to Nobody;
  - re-published on change and checked at each connection (D-0189);
  - contacts told of changes; profile keys shared in groups.
- BE-12 Avatar: encrypted blob, upload, remove, contacts' fetch, restore at start.
- BE-13 Presence: sealed batches to peers, foreground and background, audiences, invisible
  sends nothing, peers refreshed every 5 min.
- BE-14 Settings sync: encrypted records with hybrid logical clocks over `/v1/storage`
  (synced and device-only lists), every 30 s; storage key adopt and rotate.
- BE-15 Chat state synced (archived, pinned, muted until, unread, favourite, theme, lists).
  Locked chats are deliberately not synced.
- BE-16 Groups follow the account to new devices (`g/<gid>` records, external commit).
- BE-17 Username link: make, change, reset, open; start a chat by hashed username lookup.
- BE-18 Device linking (provisioning, X25519 QR, passkey or PIN step-up, signed self-list);
  passkeys (list, add, remove, assert).
- BE-19 Supervision: links, codes, policy signing and verifying, server upload and fetch.
- BE-20 Background timers:
  - security notices every 20 s;
  - outbox flush, pending media and disappearing-message expiry every 15 s;
  - typing clears after 15 s;
  - key refill and profile publish at each connect;
  - plan refresh, kept-token redeem and vault pass prefetch at start;
  - server settings at start;
  - status expiry.
- BE-21 Crash reports: opt-in, scrubbed, sent as a sealed ticket, deleted either way.
- BE-22 Alternate app icons: applied at start, synced as `s/app_icon`, reverted when Plus
  ends.
- BE-23 Maps: OSM tiles through `/v1/maps`; one-shot location.
- BE-24 Sounds: the bundled tones.
- BE-25 Voice recorder: mono 16 kHz, level meter, waveform, WAV, length cap.
- BE-26 Camera: scan, photo, video and call purposes; lens switch; torch; on-device QR decode;
  JPEG metadata stripped; QR encoding (`ui/qr.rs`).
- BE-27 Platform services:
  - vault key (Keychain, Keystore / StrongBox, DPAPI, Secret Service);
  - biometrics (not Linux);
  - passkeys (not Linux; the domain files are an owner item);
  - saving to Photos / MediaStore / `Pictures/Songbird`;
  - location;
  - screenshot blocking;
  - store purchases.

## 13. The colour scheme (kept exactly)

- CO-1 `apps/ui/theme.json`: `cssVars.theme` (radii), `cssVars.light` and `cssVars.dark` (66
  tokens each: core, sidebar, chat, status, calls, avatars 1–8, controls and surfaces). The
  values carry over byte for byte. The baseline is the file at `beb237e`, SHA-256
  `cd1520543797b8015584da7711b0ab556ac215b32f5d354b2a33e7cd40387d63`. It stays the one source:
  the M0 generator writes the Swift, Kotlin and GPUI constants from it, and a test fails when
  a generated value differs from it.
- CO-2 The platform variants in `skins.material`, `skins.fluent` and `skins.adwaita` (surface
  overrides). In PHX, Android uses Material's; GPUI desktops use Apple's base on macOS,
  Fluent's on Windows and Adwaita's on Linux, as today.
- CO-3 High contrast: `HIGH_CONTRAST_LIGHT` and `HIGH_CONTRAST_DARK` (`theming.rs:21,50`),
  applied last.
- CO-4 Merge order: base → skin → skin radii → the person's choice (System / Light / Dark /
  High contrast). Invariant: pane equals background, canvas differs from pane.
- CO-5 Radii per skin (control / small / card / sheet / bubble / pane):
  - Apple: 10 / 7 / 18 / 28 / 18 / 16, with capsule buttons;
  - Material: 4 / 8 / 20 / 28 / 20 / 24;
  - Fluent: 4–8;
  - Adwaita: 6 / 6 / 12 / 14 / 14 / 12.
- CO-6 Type: caption 12, small 13, body 14 on desktop and 16 on mobile, title 17, heading 20,
  display 28.
- CO-7 Motion: instant 120, fast 180, base 240, slow 360 ms; press scale 0.97 / 0.94; reduced
  motion respected everywhere.
- CO-8 Minimum touch target 48.
- CO-9 Chat themes ×7: Dusk, Rose, Sand, Moss, Sea, Slate, Night (`store/model.rs:130`,
  `chat/theme.rs`). Wallpapers ×9 (SET-12).
- CO-10 Accessibility: high contrast; reduced motion; the device text size; roles and labels;
  focus rings; status never shown by colour alone; screen readers hidden behind the lock.

## 14. Icons (kept exactly)

- IC-1 The app icon `apps/ui/assets/icon/icon.png` and the macOS icon `icon-macos.png`.
- IC-2 The 4 choosable icons Songbird, Night, Paper, Lavender (`assets/icon/*.svg` and
  `*-512.png`, the Android adaptive icons in `apps/android/src/main/res`, iOS through
  `alternate-icons.sh`).
- IC-3 The in-app glyphs (`ui/icons.rs`, Lucide shapes) and the iOS tab bar SF Symbols.

## 15. Today's mocks and gaps: implemented for real in PHX, or dropped by the owner

Not parity items. They must not be rebuilt as mocks (the no-mocks rule).

- GAP-1 WhatsApp chats bridge: demo-only (`store/ext_extras.rs:599`). Prompt 14 has its legal
  gate.
- GAP-2 Link previews made from the URL alone, with no fetch (`store/mod.rs:84-106`).
- GAP-3 Settings stored and synced but never acted on: `protect_ip_in_calls`, `auto_audio` and
  `auto_video` (only photos and documents auto-download), `security_notifications` (notices
  show regardless).
- GAP-4 The iOS NotificationService doesn't decrypt. The App Group notification preferences
  (`notify.messages`, `notify.sound`, `notify.hide_content`) are never written, so the
  extension always uses its defaults.
- GAP-5 [desktop] The notification preview's Reply and Mark as read are demo toasts.
- GAP-6 "Switch accounts": demo-only. Real accounts show "One account on this device".
- GAP-7 iCloud Drive, Google Drive, OneDrive and Dropbox backups say "Coming soon" (the owner's
  OAuth apps, VERIFY.md §3).
- GAP-8 Per-chat themes aren't gated by Plus, though the catalogue lists "Chat themes" as Plus.
- GAP-9 No language picker; strings are English only. No accent-colour picker. Text size and
  reduce motion are informational rows that follow the OS.
- GAP-10 Release token and support keys are empty (`SHIPPED_TOKEN_KEYS`, `SHIPPED_SUPPORT_KEY`;
  a VERIFY.md release item).
- GAP-11 Video recording and video picking: the camera opens a video session, but nothing
  records or encodes video. The attach sheet has no video picker either. Videos arrive only
  through Document or a desktop drop, and show as Video bubbles when the type is `video/*`.
- GAP-12 iOS extensions list only `iPhoneSimulator`. There are no entitlements in the tree
  (App Group, aps-environment, associated domains); the device build signs from
  `target/phone-test`.
- GAP-13 Android: no `ConnectionService` or full-screen call; a ring is only the generic wake
  notification. Fixed in PHX (CL-20, NT-4).
- GAP-14 `apps/ui/DESKTOP_GAPS.md` is stale: launch at login is real now
  (`store/ext_extras.rs:642`).
- GAP-15 Remote video tile left black after a share or camera track ends (D-0189). Fixed in
  the core's call controller.
- GAP-16 Sending:
  - events and shared contacts can't be sent in real chats ("This kind of message can't be
    sent in this chat yet");
  - location can't be sent in groups ("Only text can be sent in groups for now");
  - forwarding a non-text message fails the same way;
  - event RSVP never leaves the device (`store/mod.rs:883`).
- GAP-17 Mentions are styled only: no autocomplete. The chat-row "@" badge comes only from
  seed data.
- GAP-18 Pinned messages show only as a mark. There's no pinned banner or pinned list.
- GAP-19 Live location is a display-only tag. The location bubble has no tap action.
- GAP-20 Group photo: "Photos come with the media picker" when creating a group
  (`groups/create.rs:345`). Edit group info has no photo, though its copy mentions one.
- GAP-21 Reaction notifications never fire: the rule exists, but nothing produces the event.
- GAP-22 The "Admins can delete others' messages" permission is shown but never used:
  Delete for everyone is offered only for your own messages.
- GAP-23 Display that only the demo reaches:
  - the photo "HD" badge (real received photos are always `hd:false`);
  - the channel directory (real accounts follow by link only);
  - the media viewer's simulated video scrubber.
- GAP-24 The upload progress ring (`media/upload.rs:97`: Sending %, Paused, Resume) exists
  but nothing uses it.
- GAP-25 Contact info's Starred page rows can't be pressed. Group info's open the chat.
- GAP-26 The emoji picker is a fixed set of 48: no full emoji keyboard and no formatting
  toolbar. Chat rows have no swipe actions.

## 16. Messaging (chats, conversation, groups, media)

Source: `features/chat`, `features/chats`, `features/groups`, `features/media`, `contacts.rs`,
`maps.rs`, `notify.rs`, `cover.rs`, `whatsapp.rs`, and `backend/chat.rs`.

What the real backend carries today (the floor PHX must meet):

| Kind | Direct | Group |
|---|---|---|
| Text with reply quote (quote capped at 200 characters) | yes | yes |
| Polls | yes | yes |
| Photos, albums, documents, camera photo, GIF (as photo) | yes | yes |
| Voice note, view-once photo, stickers | yes | yes |
| Location | yes | GAP-16 |
| Events, shared contacts, non-text forward | GAP-16 | GAP-16 |
| Nudges | yes | not offered |

Incoming events the core must handle (`backend/chat.rs:2405`):
- message, receipts, reaction, edited, deleted, typing, pinned, poll changed, timer changed;
- profile changed, presence;
- joined group, group updated, removed from group, group rules broken;
- call;
- request answered on another of your devices.

### 16.1 Conversation

- MSG-1 Open a chat: the detail pane on desktop, a pushed page on phones. Opening marks it
  read. It can open with a reply already set (from the viewer) or a search already started
  (from contact info). There's a "Chat not found" state.
- MSG-2 Songbird links in messages open in the app: call links join, group links ask to
  join, username links open a chat (`features/mod.rs:26`).
- MSG-3 Header:
  - Back on phones;
  - the name capsule: avatar with a presence dot or the group avatar, title, and marks
    (verified, muted, WhatsApp, timer); it opens Contact info or Group info;
  - subtitle: "typing…" or "Someone is typing…"; presence plus status line, "Blocked" or
    "Tap here for contact info"; "5 people · 2 online"; "Channel · N followers";
  - call buttons: video and voice in one capsule on desktop; voice in the header and video
    in More on phones; none in channels.
- MSG-4 More menu:
  - Video call (phones), Search, Contact or Group info, Select messages;
  - Mute for 8 hours / 1 week / always, or Unmute;
  - Disappearing messages; Send a nudge (direct, not WhatsApp);
  - Clear chat, Block, Report ("the last five messages are sent"), each with a confirm.
- MSG-5 Search in chat: at least 2 characters, ignoring case and Romanian diacritics; "N of
  M" or "No results"; Older and Newer; jumps to the match and flashes it.
- MSG-6 Message list:
  - virtualized, bottom-aligned, following the newest message;
  - time labels only after a pause of 60 minutes or a new day ("Today 09:24",
    "Yesterday…", "7 Nov…");
  - sender runs within 10 minutes with joined corners; in groups the name over the first
    bubble and the avatar beside the last.
- MSG-7 System notices, centred with an icon: the encryption notice (opens the safety
  number), "Safety number changed" with Verify, timer changes, member changes.
- MSG-8 Nudge line ("You sent a nudge" / "X sent you a nudge"). An incoming nudge shakes the
  conversation unless nudges are off globally or for that person.
- MSG-9 [phone] Swipe right to reply.
- MSG-10 Typing indicator: three animated dots in a bubble at the end.
- MSG-11 Jump to latest: a floating button with the unseen count; reaching the end marks
  read.
- MSG-12 Jump to a message with a highlight flash, from a quote or search; "That message is
  no longer in this chat".
- MSG-13 Backdrop: the Settings → Chats wallpaper while the chat keeps the default theme; a
  chat scene (faint artwork from an installed Scene pack) behind the messages.
- MSG-14 [desktop] Drop files into the chat (DT-7): uploaded, an all-image drop sent as
  photos.
- MSG-15 [desktop] Keys: Escape closes the topmost layer (menu, popover, selection, search,
  edit, reply, recording); Up edits your last text when the draft is empty.

### 16.2 Bubbles and message actions

- MSG-16 Message menu on long press or right-click: a lifted copy of the bubble, the reaction
  bar and the actions menu. Holding an album selects the whole album.
- MSG-17 [desktop] Hover: a sent-time tooltip and a ⌄ "Message actions" button.
- MSG-18 Decorations: "Forwarded"; the reply quote (tap scrolls to the original, "Message not
  found" if gone); starred ★, pinned 📌 and "Edited" marks.
- MSG-19 Reaction chips on the bubble's lower edge: emoji and count, highlighted when one is
  yours, tap to toggle, a pop when they change. One reaction per person per message.
- MSG-20 Quick reactions: the 6 default slots from settings (SET-12) and "+" for a 48-emoji
  sheet.
- MSG-21 Receipts, under your latest message only:
  - circles: sending (faint ring), sent (ring with check), delivered (two rings),
    read or played (filled);
  - groups say "Read by N";
  - failed: "Not sent · Retry"; an album retries only its failed items.
- MSG-22 Actions:
  - Reply; Copy (text and links); Forward;
  - Star (a synced record); Pin (for everyone);
  - Edit (your own text or link, within 15 minutes);
  - Message info (your own); Select; Delete.
- MSG-23 Multi-select: "N selected", Star (toggles all), Copy (oldest first, joined),
  Forward, Delete, Cancel; a check circle and tint per row; an album selects as one.
- MSG-24 Forward sheet: up to 5 chats; "Forwarded" / "Forwarded to N chats"; the copy is
  marked Forwarded.
- MSG-25 Delete sheet: Delete for everyone only when every selected message is yours (it
  leaves a "deleted" placeholder); Delete for me.
- MSG-26 Message info: a preview bubble on the chat's canvas.
  - Direct: Sent / Delivered / Read or Played with times, or "Not sent" with "Tap the
    message to try again".
  - Groups: Read by, Delivered to, Not delivered yet ("Their phone may be off"), each
    person with a time; "Earlier" when the time is unknown.

### 16.3 Message types

- MSG-27 Text: `*bold*` and `_italic_` (WhatsApp rules), tappable `http(s)://` links,
  styled `@name`.
- MSG-28 Link preview card: title and site; tap opens, hold opens the menu. Today it is made
  from the URL alone (GAP-2).
- MSG-29 Photo:
  - sized to its aspect ratio, optional caption, tap opens the viewer;
  - a blurhash stand-in until downloaded; a spinner while sending or downloading;
  - Download, and Retry after a failed download.
- MSG-30 Video: poster, play button, duration badge, caption; opens the viewer, which plays
  real video in the platform player.
- MSG-31 Album: 4 or more photos or videos sent together, a 2×2 grid with "+N"; spinners for
  items still arriving; each item stays its own message; grouped by album tag, or by time
  for older messages.
- MSG-32 Voice note: play and pause; the real waveform filling as it plays; time left; an
  unplayed dot; speed 1× → 1.5× → 2×; consecutive notes play on; a "played" receipt.
- MSG-33 File: name and "kind · size"; Download saves where you choose.
- MSG-34 Poll: question; "Select one" or "Select one or more"; vote bars and counts; tap to
  vote and again to remove; the author's Close poll, then "Final results".
- MSG-35 Event: title, when, where, "N going", Going / Not going (GAP-16).
- MSG-36 Shared contact: avatar, name, @handle; Message (or "They're not on Songbird yet");
  Save to contacts / "Saved".
- MSG-37 Location: a real OSM map at zoom 15 with a pin and label (GAP-19).
- MSG-38 Sticker: a large emoji or pack artwork. Sound stickers have a speaker button and
  play once per session when allowed.
- MSG-39 View once: a "1" badge; "Tap to view" / "Sent" / "Opened". It shows once on a full
  screen page ("Already viewed." afterwards); the file is consumed on open.
- MSG-40 Call record: direction, voice or video, missed in red, length or "Tap to call
  back", Call back.
- MSG-41 Deleted: "You deleted this message" / "This message was deleted".

### 16.4 Composer

- MSG-42 Input capsule: Attach (+), a field growing to 6 lines, Emoji, and a Send / Mic
  button that morphs between the two. Placeholder "Message" (or "Message on WhatsApp").
  Enter sends per the setting.
- MSG-43 Per-chat drafts, shown as "Draft:" in the list; typing indicators sent when the
  setting is on; picking an attachment keeps the typed text.
- MSG-44 Reply or Edit bar with Cancel.
- MSG-45 Emoji sheet: 48 emoji inserted into the draft.
- MSG-46 Voice recording:
  - [phone] hold the mic; slide left past 110pt to cancel; slide up to lock; release sends;
  - a tap, or any press on desktop, starts locked with Delete and Send;
  - a breathing red dot and timer;
  - the microphone permission; "Too short to send"; auto-send at the length cap.
- MSG-47 Bars that replace the composer:
  - message request: "X is not in your contacts. They won't know you've seen their message
    until you accept.", with Block (blocks and deletes the chat), Report, Accept;
  - blocked: "You blocked this contact. Tap to unblock.";
  - announcement group: "Only admins can send messages.";
  - channel follower: Mute / Unmute.

### 16.5 Attach

- MSG-48 Attach sheet on phones, a popover on desktop; footnote "Files and photos are
  end-to-end encrypted too."
- MSG-49 Photos: the system picker, up to 30; Standard scales to 1600px and HD keeps full
  size (SET-15); photos picked together go as one album.
- MSG-50 Camera: live preview, Flip, Take photo; metadata stripped; never saved to the
  library.
- MSG-51 View once: pick one photo.
- MSG-52 Document: the system file picker, up to 10 files, 256 MB each.
- MSG-53 Location picker "Send a location": the map moves under a fixed pin, "Use my
  location" (with permission errors), "Send this location".
- MSG-54 Contact: your non-blocked contacts.
- MSG-55 Poll creator: question, 4 options, "Allow multiple answers"; needs a question and 2
  options.
- MSG-56 Event creator: name, when (free text), where (optional).
- MSG-57 Stickers sheet:
  - built-in "Songbird friends" (12);
  - installed packs with artwork, and sound-sticker packs;
  - GIFs: trending, or search after a 350 ms pause, through the privacy proxy, sent as an
    encrypted photo.
- MSG-58 WhatsApp chats hide Poll and Event with a note.

### 16.6 Disappearing messages and nudges

- MSG-59 Disappearing messages: Off / 24 hours / 7 days / 4 weeks for everyone in the chat;
  a system notice; expired messages swept; a timer icon in the header and the row; saving
  media disabled while on.
- MSG-60 Nudge: "Send a nudge?" asked once per device; sent on the attention channel;
  blocked by parental rules with a toast.

### 16.7 Contact info

- MSG-61 Identity: 112pt avatar, name with the verified shield, @handle, presence, status
  pill, WhatsApp tag. Quick actions Audio, Video, Search. About.
- MSG-62 Media, links and docs: a count and a strip of 8; the full page has Media / Docs /
  Links tabs with empty states; links open in the browser.
- MSG-63 Save to contacts / "In your contacts"; Starred messages (GAP-25); Mute.
- MSG-64 Theme: the 7 chat themes (CO-9), applied live, synced to your own devices only.
  Chat scene: None or an installed Scene pack, synced.
- MSG-65 Disappearing messages; Lock chat (needs an app passcode first); Encryption (the
  safety number, DEV-4); Groups in common, each opening the group.
- MSG-66 Danger zone: Export chat (`.txt`), Clear chat, Block / Unblock, Report, each
  confirmed where destructive.

### 16.8 Chat list

- MSG-67 Header: New chat (a FAB on Material). More: New group, Chat lists, Mark all as
  read, and the views Favourites, Groups, Channels (each toggles back to All).
- MSG-68 Search "Search chats and messages": sections Chats / Messages (match highlighted)
  / Contacts; ignores case and accents; locked chats and requests excluded; ⌘K and ⌘F
  focus it on desktop.
- MSG-69 The unread toggle; the lists capsule (All, your lists, the WhatsApp segment, the
  chosen view, "Manage chat lists").
- MSG-70 Pinned people: up to 8 pinned chats as large avatars (2×4) with an unread ring and
  the same menu; further pins stay in the list.
- MSG-71 [desktop] "Needs a reply": unread unmuted chats from others or with mentions; 5
  shown with "Show all N"; then "Recent".
- MSG-72 "N message requests"; empty states per view with "Start a chat" or "Show all
  chats"; footer rows "Locked chats" and "Archived · N" with an unread dot.
- MSG-73 Chat row:
  - avatar with presence; the name bold when unread; verified, lock and WhatsApp marks;
  - unread dot and time;
  - preview: "Draft: …" in the accent, "typing…", "Sender: text" in groups, a failed-send
    warning, a mic for voice;
  - timer, muted and pinned icons; the "@" badge; the unread count when above 1.
- MSG-74 Row menu (right-click, or a long-press sheet): Pin, Mute (always), Archive, Mark as
  read or unread, Favourite, Add to list (checkable, plus "New list…"), Lock, Delete (with
  confirm; closes the chat if open).
- MSG-75 Synced across devices: pinned, archived, muted until, marked unread, favourite,
  theme, lists (BE-15). Timed mutes lift every minute (NT-5).
- MSG-76 Archived page with "Keep chats archived"; without it, a new message unarchives.
- MSG-77 Message requests page: "Someone new" / "Not in your contacts" cards; Block, Report
  and block (both confirmed), Accept. Answering on one device clears it on the others.
- MSG-78 Locked chats page: opens only with the app passcode, with the back-off ("Too many
  wrong tries. Wait N seconds."); "Set a passcode" when none is set.
- MSG-79 Chat lists page: create (no duplicate names), delete (the chats stay), the chats in
  each list.
- MSG-80 New chat:
  - search by name or username, and "Message this username on Songbird" (resolves a
    username, call link or join link);
  - New group, New community (to Spaces), New broadcast list, New channel (real accounts
    only), Invite a friend;
  - Scan QR code with "Copy your link";
  - saved contacts; "Contacts on Songbird" A–Z.
- MSG-81 Broadcast lists: create with at least 2 people (SET-18).

### 16.9 Groups, spaces and channels

- MSG-82 Spaces tab: the intro card "Bring your groups together", or space blocks with their
  groups; the Channels section with "Find channels".
- MSG-83 New group: pick members (search, chips, at least one) → details (name at most 100
  characters, disappearing segment, "Members can add others", "Approve new members") →
  share the invite link (Copy, Share…, Open group). A real MLS group.
- MSG-84 Group info:
  - avatar, "Group · N members", description, Edit (name and description);
  - tiles Audio, Video, Add, Search (a group search page), gated by permissions with a
    "who to ask" toast;
  - Media / Links / Docs shelves; Starred messages (rows open the chat);
  - Mute, Theme, Disappearing messages, Lock chat, the Encryption explainer;
  - admin rows: Group permissions, Invite via link, Join requests (count), View member
    changes.
- MSG-85 Members: search, Add members, role tags. The member sheet: Message, Make or
  Dismiss admin, View safety number, Remove (with confirm). The owner can't be removed.
- MSG-86 Exit group (an owner sees who becomes owner next); Report group.
- MSG-87 Roles and permissions:
  - members can edit group info, add members, send messages (off = announcement group),
    pin messages, start calls;
  - admins approve new members and can delete others' messages (GAP-22);
  - in real groups Pin and Delete-others are fixed: "Set by Songbird for every group";
  - members see the page read-only with "Only admins can…".
- MSG-88 Invite link page: link, QR, Copy, Share…, Reset (with confirm); expires Never / 1
  day / 7 days; joins No limit / 1 / 10 / 100; Approve new members.
- MSG-89 Join requests (Approve / Reject); the member changes log from the encrypted change
  log; joining by link asks to join.
- MSG-90 Space home "Space · …": Add group (create new, or one you admin); announcements;
  its groups; invite members by link; Members; Leave space (with confirm). New space: name,
  description.
- MSG-91 Channels: info with Mute, Share (copies the link), Unfollow; admins' posting tools
  (New post, Poll, Channel admins); Report channel; "Follow by link" with a
  `songbird.chat/g#` link (GAP-23 for the directory).

### 16.10 Media

- MSG-92 Media viewer:
  - full screen on a dark surface;
  - move through the chat's photos and videos by swipe, arrow keys, or Prev / Next on
    desktop;
  - zoom 1–4× by pinch, +/− or the desktop buttons;
  - Escape closes; sender, time and "N of M"; caption;
  - actions: Reply, Forward, Star, Save to library (disabled with a reason in locked or
    disappearing chats), Delete for me (with confirm).
- MSG-93 Received media saved to Photos automatically when "Save to photos" is on; photos
  auto-download per the table (SET-15).
- MSG-94 Stickers and packs: installed packs by kind (Stickers, Scenes, Sound stickers,
  emoticons), move up or down, remove; add from a pack link with progress and Cancel; the
  picker preview; the GIF privacy note.

### 16.11 Notifications, cover, maps, WhatsApp

- MSG-95 Notification rules (NT-1, in full):
  - separate switches for direct messages and groups;
  - muted chats silent; nothing for the chat you're reading in a focused window;
  - groups prefix the sender;
  - calls ring even in muted or open chats;
  - "Hide notification content" shows "Songbird / New message / Incoming call";
  - sound off makes them silent;
  - a newer notice replaces the older one per chat;
  - parental quiet hours suppress everything.
- MSG-96 The badge follows the unread total; permission asked once; the message tone or
  "None"; pressing a notification opens its chat and window.
- MSG-97 Screen cover (LK-4): "Hidden while your screen is recorded or shared." on iOS.
- MSG-98 Map view: self-hosted OSM vector tiles drawn on a canvas, pan, zoom buttons, dark
  styling.
- MSG-99 WhatsApp chats (GAP-1): the opt-in screen, linking by QR or pairing code, "Show
  WhatsApp chats" in all chats or separately, the feature table, privacy rows, Unlink. In
  chat: the tag, the placeholder, no polls, events or nudges. Real accounts see "WhatsApp
  chats aren't available yet".

Not a user feature, so not carried over: the debug-only component gallery
(`features/gallery.rs`), and preview-only demo arrivals (`notify.rs:201`).
