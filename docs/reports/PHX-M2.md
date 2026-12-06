# PHX M2: the core's services

Milestone M2 of `PHX-plan.md`: the core's services, built in `crates/session` and exposed
through `crates/songbird-ffi`. The FFI follows BoltFFI's fast paths: ids cross as bytes, state
lives in Observables, events go on the broadcast. Behaviour follows the NSH app (`apps/ui`, the
frozen reference).

**Result: onboarding, chats and conversation are ready, so M3 can start.** The same holds for
groups, contacts, settings sync, media, notification rules, call history and call links, the
account's PIN, report and deletion, and devices and linking. Each is tested headless against the
compose stack, and the tests run in CI's `core` job. Both phone shells reach Ready on the new
core: the iOS simulator and the Android emulator.

**Still open in M2: backups and plans.** The plan lets M2 continue beside M3, so this is a
checkpoint, not the end of M2. The section "Still open in M2" says where each stands.

The tests found two bugs, both now fixed:

- An admin or owner leaving a group was never committed, in the NSH app too. app-core sent roles
  that the roles rule refuses (D-0214).
- `set_timer` accepted any length.

Decisions D-0203 to D-0215.

## What was done

### 1. The services (`crates/session`)

Each service is a set of `impl Core` methods that send jobs to the `Messenger` actor. Long work
(proof of work, uploads, thumbnails, the link's polling) runs off the actor (D-0206). State
lives in Observables, and the views rebuild on `touch()` (D-0204). Synced settings use the NSH
app's record formats (`s/`, `c/<hex>/state`, `c/<id>/stars`, `nudges`, `k/`, `g/`; D-0205), so
a desktop on the NSH app and a phone on the native app agree.

| Service | Module | What it covers |
| --- | --- | --- |
| Account and onboarding | `onboarding.rs`, `profile.rs` | register with a username, claim and check names, username links, invites, the profile and status, other people's profiles |
| Chats | `chats.rs` | the chat list; pin, archive, mute, mark unread, favourites, themes, lists, lock, drafts; read; delete and clear; message requests; search |
| Conversation | `conversation.rs`, `answers.rs` | open a chat with a window; text with replies, edits, deletes for everyone or for me, reactions, typing, voice played, view once, polls, pins and the pinned list (GAP-18), timers, location, contacts, events, forwarding (GAP-16), stars, nudges, receipts |
| Media | `media.rs` | send files and albums, fetch a file, forward files |
| Groups | `groups.rs` | groups, channels and communities; members, roles, policy, info, invite links, join requests, change log, report |
| Contacts | `contacts.rs` | saved contacts, buddy groups, block and unblock, report, safety numbers, verification, identity changes |
| Settings | `settings.rs`, `prefs.rs` | synced and device settings, server settings, sync now, sync problems |
| Notification rules | `notify.rs` | the NSH app's `decide()`: a `CoreEvent::Notice` for each message, reaction (GAP-21) and incoming call that should notify, with the chat's mute, the private preview, the app's focus and the badge (D-0210) |
| Call history and links | `calls_log.rs` | the core records each call as it ends, with the NSH app's direction rules (D-0211); call links can be made, listed, described and revoked |
| Devices and linking | `link.rs` | see below (D-0208) |
| The account | `leaving.rs` | two-step PIN, the account report, delete the account, log this device out (D-0212) |

**Linking (the owner's direction).** The desktop doesn't register. It shows a
`SONGBIRD:LINK:` code; the phone reads it and links it, as WhatsApp does (PROTOCOL §4.6):

- The phone checks the code and gets a link token. It seals the account's secrets to the
  desktop's key, puts them on the provisioning channel, and waits for the desktop to appear in
  the device list. It checks the confirmation tag, then signs the new device list.
- The desktop opens the provisioning, answers a two-step PIN or passkey when the account has one
  (`NeedsFactor`, `WrongFactor`), and starts as a linked device. It publishes its keys and key
  packages, not the device list or the profile.
- The main phone renames devices and logs them out. When the phone is left as the only device,
  it rotates the storage key.
- The account's profile and profile key reach linked devices through two new synced records,
  `a/profile` and `a/profile_key`. The NSH app ignores `a/` (D-0209). A desktop therefore seals
  with the same profile key as the phone, and contacts keep reading the account's profile.

`register` stays for the phone.

### 2. The FFI (`crates/songbird-ffi`)

`services.rs` exposes every service above:

- ids are `Vec<u8>`;
- the views are snapshot plus `EventSubscription` pairs: `chat_list`/`chat_lists`,
  `conversation`/`conversations`, `settings`/`settings_changes`, `profile`/`profiles`,
  `saved_contacts`/`contact_lists`, `call_history`/`call_histories`, `sync_problems`;
- errors cross as `CoreFailure` (D-0207): `Rejected` for input the screen should have caught,
  `Explained` for a sentence the screen shows as it is.

New in this milestone, beyond M1's surface:

- `CoreEvent::Notice { notice: Notification }`, with `NoticeKind`, title, body, `silent` and
  tone. The platform shows it; it decides nothing itself.
- `set_app_focused(bool)`: the shells call it when they come to the front or leave it. Notices
  for the open chat are then silent. `badge()` gives the unread count for the app icon.
- `MessageEntry.edited`. The text is the latest edit.
- Linking: `is_main_device`, `link_code`, `accept_link`, `link_with_pin`,
  `link_passkey_challenge`, `link_with_passkey`, `cancel_link`, `link_device`, `devices`
  (`Device.current` marks this one), `rename_device`, `remove_device`.
- `call_history`, `clear_call_history` (an empty list clears all), `create_call_link`,
  `call_links`, `revoke_call_link`, `describe_call_link`.
- `pinned`, `set_pin`, `clear_pin`, `account_report`, `delete_account`, `forget_this_device`.

### 3. Tests against the stack (`crates/songbird-ffi/tests`)

These are real cores in one process, with no UI, against the real `songbird-api` and
`songbird-delivery` on the compose stack:

- **`services.rs`.** Covers:
  - onboarding: usernames, links, finding people;
  - chats and their state, drafts, search;
  - conversation: replies, reactions, edits, deletes, polls, stars, pins and the pinned list;
  - a group with places, contacts and events;
  - saved contacts;
  - settings sync and the server settings;
  - files;
  - notices for a message and a reaction;
  - call links.
- **`group_admin.rs`.** Covers:
  - invites;
  - the disappearing-messages timer on both sides, with other lengths refused;
  - matching safety numbers and verification;
  - forwarding, marked as forwarded;
  - blocking and unblocking;
  - a group's added and removed members, an admin role on both sides, and the policy on both
    sides;
  - an invite link with approval: the request, the approval, the join, revoking the link;
  - the change log;
  - an admin leaving;
  - a channel, and a community with a group in it.
- **`linking.rs`.** In order:
  1. A desktop that never registers is linked by the phone.
  2. The signed list names both devices, and the phone renames the desktop.
  3. The profile reaches the desktop through the synced records.
  4. A message to the account reaches both devices.
  5. The desktop's message reaches the other person, and the phone sees it as its own.
  6. The other person still reads the account's profile.
  7. With a PIN, a second desktop is refused with the wrong PIN and linked with the right one.
     That desktop then logs itself out and can be linked again.
  8. The account report runs.
  9. The phone logs the desktops out.
  10. The account is deleted, and the core stays up with no account.
- **`two_cores.rs`.** M1's gate, plus call history: the callee records Incoming, the caller
  Outgoing, and a busy callee's caller Outgoing with 0 s.
- `tests/common/phone.rs` holds a small `Phone` helper that the tests share.

**Fixed along the way.**

- **Leaving (app-core, D-0214).** When a member leaves, the device that receives the leave
  commits it. `commit_pending` kept the leaver's role in the roles, which the roles rule
  refuses. Every member got 403, and app-core dropped the error, so an admin or owner never left
  anyone's group. It now drops the leaver's entry and, when the last owner leaves, names the
  heir the rule asks for. A unit test checks the result against the server's own `authorize`.
- **`set_timer`.** It validated through `Disappear::of_secs`, which snaps any length to a
  choice, so it refused nothing. It now takes exactly 0, a day, a week or 4 weeks.

CI's `core` job already runs `cargo test --locked` in `crates/songbird-ffi` with
`SONGBIRD_REQUIRE_STACK=1`, so the new tests run there with no skipping. The step is renamed to
say so.

## Checks run for this commit

| Check | Result |
| --- | --- |
| `cargo test --tests` in `crates/songbird-ffi` against the compose stack (this Mac) | all pass: unit 3, `group_admin` 13 s, `linking` 14 s, `services` 4 s, `two_cores` 8.4 s |
| `group_admin` repeated | 10 passes in a row after the retry for the directory window (below) |
| `linking` repeated | 7 passes in a row. One earlier run timed out on a 30 s wait while an `xcodebuild` loaded the Mac, so those two waits are now 60 s |
| `cargo test` in `crates/session`, `crates/app-core` | 62 and 60 passed |
| `cargo clippy --all-targets -D warnings` in `crates/songbird-ffi` | clean |
| `cargo clippy -p songbird-session -p songbird-app-core --all-targets -D warnings` | clean |
| `cargo fmt --check` (session, ffi, tests) | clean on every file this branch touches |
| `cargo deny check` in `crates/songbird-ffi` | advisories, bans, licences and sources ok |
| `scripts/build-core.sh ios`, `xcodebuild` for the simulator | built |
| iOS simulator (iPhone 18 Pro) | **Ready**: `PHX-M2/ios-simulator-core.png` |
| `xcodebuild` for the iPhone (signed, team 69QGT49729) | built; installed and launched on the iPhone 18 Pro Max through VMPal; no crash reports |
| `scripts/build-core.sh android`, `gradle assembleDebug` | built |
| Android emulator `songbird-pixel` | **Ready**: `PHX-M2/android-emulator-core.png` |
| `apps/ui` (NSH) | unchanged; `cargo check --locked` passes against the changed app-core |

## Not verified, and why

- **The iPhone's screen.** The signed build installed and launched on the iPhone 18 Pro Max
  through VMPal, with no crash reports. The phone was locked (`passcodeRequired`), so VMPal
  couldn't read its screen to confirm "Ready". Unlocking it is the owner's step. It's the same
  build that reads Ready on the simulator.
- **The `core` CI job on GitHub.** Nothing was pushed, as asked.
- **Root `cargo fmt --check`** still flags `crates/router/tests/valkey_live.rs` and
  `apps/calls-media/src/lib.rs`. This branch doesn't touch either, and M1 noted the same.
- **A group change seconds after registering can be refused.** The api checks a commit's added
  devices against its own copy of the directory, which follows the registry once a second
  (`directory_poll_ms`). A device registered moments before is refused with 400 "credential"
  until it shows there. In `group_admin`, which adds people within about two seconds of
  registering them, that was 2 runs in 10. The test retries those two calls, and passed 10 of
  10 afterwards. People are rarely added that soon after registering. The server could look a
  missing device up in the registry before refusing, as its prune path does
  (`services/api/src/groups.rs`, `looked_up`). That is a server follow-up, not M2's.
- **Passkey linking** is built (`link_passkey_challenge`, `link_with_passkey`), but the stack
  test covers only the PIN. A passkey needs a platform authenticator, so M3 tests it on the
  phone.

## Still open in M2

- **Backups.** The NSH module is about 2,000 lines, and app-core has `backup_chats`,
  `backup_messages` and `restore_*`. It covers:
  - the recovery key;
  - the destinations (a folder, the server; GAP-7's cloud drives wait for the owner's OAuth
    apps);
  - snapshot and restore of the account, settings, contacts and every chat and message, with
    media when chosen;
  - scheduled runs;
  - account recovery;
  - the LAN transfer to a new phone.

  It needs its own stack test (back up, erase, restore, read the messages again).
- **Plans.** Plus, entitlements and the store's receipts (about 1,000 lines in NSH). GAP-8
  (themes gated by Plus) goes with it.
- **Development TLS on the LAN (D-0215).** The CA and certificate scripts, TLS on the api and
  delivery, and the development builds' pinned CA.
- **Joining a call link's room.** Links are made, listed and revoked. Joining one is the call
  controller's work (lobby, admitting people), next to group calls.
- **Gaps left in the core**:
  - **GAP-2:** fetch link previews.
  - **GAP-3:** act on `auto_audio` and `auto_video` (auto-download), `protect_ip_in_calls` and
    `security_notifications`.
  - **GAP-24:** upload progress as a stream.
  - **Event RSVPs (from GAP-16):** answering an event doesn't leave the device yet.
- **Retrying a leave commit.** app-core commits a leave as it arrives and drops any error (a
  429 from the server's commit budget, for one). The leave is then committed with that member's
  next commit, or by another member. A retry belongs in app-core (D-0214).
- **GAP-22 moves to an app-core rule (D-0213).** Admins deleting others' messages needs the
  group's rule in app-core first. The core can't add it by itself.
- **Not the core's work.** These are the screens' work in M3–M5:
  - GAP-17 (mention autocomplete; the core has the text and the members);
  - GAP-19 (opening a location);
  - GAP-20 (picking a group photo);
  - GAP-25 and GAP-26 (the starred page and the emoji keyboard);
  - GAP-4 and GAP-12 (the NotificationService and entitlements, M3);
  - GAP-13 (Android's `ConnectionService`, M4);
  - GAP-5 and GAP-14 (the desktop, M5).

  GAP-1, GAP-6, GAP-9 and GAP-10 are product and release questions, not code. GAP-11 (recording
  video) is the camera screen's. GAP-15 was fixed in M1's call controller. GAP-23 is the NSH
  demo's alone.

## What M3 must know

- **Onboarding, chats and conversation are ready.** Build the screens on `chat_list`,
  `conversation`, `profile` and `settings` and their streams. Commands are the `Core` methods;
  a `CoreFailure::Explained` sentence is shown as it is.
- **Open one chat at a time.** `open_chat(chat, window)` fills `conversation`, and
  `close_chat()` empties it. `messages` and `message` page through older ones.
- **Notices.** Listen for `CoreEvent::Notice` and show it as a local notification. Call
  `set_app_focused` on foreground and background changes. Set the icon badge from `badge()`.
  Push (the NotificationService) is M3's own work; the rules it should follow are `notify.rs`.
- **Linking.** The phone's Settings has "Linked devices": a scanner for the desktop's code
  (`link_device`), the list (`devices`), rename and log out. `link_code` and `accept_link` are
  for the desktop (M5), which opens on its code instead of onboarding.
- **The server's group-change budget.** Each device gets 2 group changes a second, with a burst
  of 10. That covers creating, adding, removing, roles, policy, links and approvals, and isn't
  configurable. A person tapping through screens stays inside it, but a screen that sends
  several changes at once (create a group, then set its roles and link) can get
  `Failed(Server 429)`. Such a screen should space its changes or retry after a moment.
  `group_admin.rs` waits for the budget twice.
- **`Device.current`.** The field is `current`, not `this_device`; the name follows the lint.
- **Phones reach a LAN backend over development TLS (D-0215, the owner's choice).** The design:
  - a per-machine development CA in `target/`, never committed;
  - a certificate for the Mac's LAN IP;
  - the api and delivery serving TLS;
  - development builds trusting that CA only for that endpoint;
  - no plaintext path in any build.

  It isn't built yet; it's part of what remains in M2. Until it is, phone testing uses
  Songbird's servers or a machine-local backend.
- **Build:** `scripts/build-core.sh ios|android`. After changing any FFI type or export, run
  `boltffi generate swift` (and kotlin), or the build stops on a stale descriptor.
