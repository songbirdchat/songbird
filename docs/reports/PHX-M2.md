# PHX M2: the core's services

Milestone M2 of `PHX-plan.md`: the core's services, built in `crates/session` and exposed
through `crates/songbird-ffi`. The FFI follows BoltFFI's fast paths: ids cross as bytes, state
lives in Observables, events go on the broadcast. Behaviour follows the NSH app (`apps/ui`, the
frozen reference).

**Result: M2 is done. Every service of the NSH app's backend now runs in the core.** That is:

- onboarding, chats and conversation;
- groups, contacts and settings sync;
- media, notification rules, call history and call links (joining their calls included);
- the account's PIN, report and deletion;
- devices and linking;
- backups, restore, account recovery and the transfer to a new phone;
- plans, Family seats, support and invites;
- link previews through Songbird's content relay.

Each is tested headless against the compose stack, and the tests run in CI's `core` job. Phones
test against the Mac's backend over development TLS (D-0215, D-0221). Both phone shells reach
Ready on the finished core: the iOS simulator, the owner's iPhone and the Android emulator.

**The core's gaps from `PHX-features.md` §15 are closed where the core can close them:**
GAP-2, GAP-3, GAP-8, GAP-16, GAP-18, GAP-21, GAP-22 and GAP-24. GAP-7 is closed for Nextcloud
and S3; the cloud drives wait for Songbird's own sign-in with each service. The section "The
§15 gaps" lists each gap ID: closed here, or left for M3 or later, and why.

The tests found these bugs, all now fixed:

- An admin or owner leaving a group was never committed, in the NSH app too. app-core sent roles
  that the roles rule refuses (D-0214).
- `set_timer` accepted any length.
- A file message sent without a connection stayed "Sending" for good. On reconnect the core
  sent only texts and group messages (D-0219).
- A newly linked device got no sync copies from the account's other linked devices, and those
  devices never learned of it (D-0218). They sent only to the devices they had stored, and
  never refreshed after a device mismatch.
- Deleting a message or a chat left its event answers behind (D-0218).
- A leave's commit was tried once and its error dropped (D-0220).
- A Family seat made before the first payment answered 404, in the NSH app too, so its member
  read "This seat is no longer in the family" (D-0225).

Decisions D-0203 to D-0225.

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
| Conversation | `conversation.rs`, `answers.rs` | open a chat with a window; text with replies, edits, deletes for everyone or for me, moderators deleting others' group messages (GAP-22), reactions, typing, voice played, view once, polls, pins and the pinned list (GAP-18), timers, location, contacts, events and their answers (RSVPs), forwarding (GAP-16), stars, nudges, receipts |
| Media | `media.rs`, `autoload.rs`, `uploads.rs` | send files and albums, fetch a file, forward files; auto-download by kind and by the link in use (GAP-3); upload progress, paused offline and resumed on reconnect (GAP-24) |
| Security notices | `security.rs` | key-transparency and device-list notices: lines in the chat, account alerts, a key-log fork (GAP-3, D-0218) |
| Groups | `groups.rs` | groups, channels and communities; members, roles, policy, info, invite links, join requests, change log, report |
| Contacts | `contacts.rs` | saved contacts, buddy groups, block and unblock, report, safety numbers, verification, identity changes |
| Settings | `settings.rs`, `prefs.rs` | synced and device settings, server settings, sync now, sync problems |
| Notification rules | `notify.rs` | the NSH app's `decide()`: a `CoreEvent::Notice` for each message, reaction (GAP-21) and incoming call that should notify, with the chat's mute, the private preview, the app's focus and the badge (D-0210) |
| Call history and links | `calls_log.rs` | the core records each call as it ends, with the NSH app's direction rules (D-0211); call links can be made, listed, described and revoked |
| Devices and linking | `link.rs` | see below (D-0208) |
| The account | `leaving.rs` | two-step PIN, the account report, delete the account, log this device out (D-0212) |
| Call links' calls | `core.rs`, the call controller | join a link's call; the lobby, admitting people, per-device link keys, the link's name, raised hands (D-0223) |
| Link previews | `preview.rs` | the composer's card and the sent card, fetched through Songbird's content relay with the device's own TLS to the site (GAP-2, D-0222) |
| Backups | `backup.rs`, `tokens.rs` | the recovery key; Songbird's vault (blinded passes), a folder, Nextcloud, S3; scheduled runs; restore; account recovery as the main phone; the transfer to a new phone (D-0224) |
| Plans | `plans.rs` | the entitlement and standing; checkout, renewal and store purchases; Family seats; support tickets; invite links and codes; Plus for chat themes (GAP-8, D-0225) |
| Development TLS | `tls.rs` | a development build trusts the machine's CA for the LAN backend's private addresses only (D-0221) |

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
- Moderation (GAP-22): `GroupDetails.may_moderate` and `delete_member_message`.
- Events (GAP-16): `rsvp(chat, author, id, Rsvp)`. The `Event` body carries `going`, `maybe`,
  `declined` and this account's `mine`.
- Auto-download (GAP-3): `set_metered(bool)`, which the shells call as the link changes, and
  `MessageEntry.downloaded`.
- Security notices (GAP-3): `CoreEvent::Security { alert }` (`NewDevices`, `KeyLogFork`),
  `ConversationView.security` (lines with `at_ms`, placed among the messages by time), and
  `key_log`/`key_log_states`.
- Uploads (GAP-24): `uploads`/`upload_lists` (message, file, files, sent, size, paused) and
  `resume_uploads`.
- Development TLS (D-0221): `CoreConfig.dev_ca`, taken only by a `dev-tls` build;
  `SongbirdCore.devConfig` in the shells.
- Previews (GAP-2): `link_preview(text)`, `CoreConfig.content_relay`.
- Link calls (D-0223): `start_group_call`, `join_call_link`, `admit`, `set_hand`, the lobby
  stage, the `NotAdmitted` end, `CallInfo.link` and `hand`.
- Backups (D-0224): `recovery_key`, `backup_settings`/`set_backup_settings` (`BackupPlace`,
  `BackupEvery`, Nextcloud and S3 logins), `backup_place_unavailable`, `backup_state`/
  `backup_states`, `back_up_now`, `delete_backup`, `restore_backup`, and the transfer's
  `transfer_listen`, `transfer_connect`, `transfer_confirm`, `transfer_send` with
  `transfer_stage`/`transfer_stages`.
- Plans (D-0225): `plan`/`plan_states`, `refresh_plan`, `checkout`, `subscription`,
  `set_renewal`, `use_store_purchase`, `renew`; `family_seats`, `family_invite`,
  `family_remove`, `join_family`, `has_seat`, `claim_seat`, `leave_family`; `open_ticket`,
  `tickets`, `read_ticket`, `close_ticket`; `my_invite_link`, `invite_codes`.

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
  - files: a 400 KB file showing in `uploads` while it goes, a document downloading by itself
    on Wi-Fi, and a PDF waiting for a tap on a metered link;
  - event answers: the last answer winning, the counts and `mine`, a non-event refused;
  - notices for a message and a reaction;
  - call links.
- **`group_admin.rs`.** Covers:
  - invites;
  - the disappearing-messages timer on both sides, with other lengths refused;
  - matching safety numbers and verification;
  - a member's delete of another's message refused, an admin's reaching everyone (GAP-22);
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
  8. Security notices: that laptop writes to the other person. Its copy reaches the first
     desktop. The other person's chat gets "linked a new device", and the first desktop gets the
     `NewDevices` alert. The laptop then logs itself out and can be linked again.
  9. The account report runs.
  10. The phone logs the desktops out.
  11. The account is deleted, and the core stays up with no account.
- **`two_cores.rs`.** M1's gate, plus call history: the callee records Incoming, the caller
  Outgoing, and a busy callee's caller Outgoing with 0 s.
- **`dev_tls.rs`** (`--features dev-tls`). The api and delivery over TLS with a development CA:
  two cores register and exchange a text and a file; a core without the CA is refused.
- **`call_links.rs`.** With real LiveKit: the maker joins straight in; a stranger waits in the
  lobby and is let in; each names the other by the account whose device sent the key; audio
  decrypts both ways; a raised hand and the link's name arrive; someone turned away ends
  `NotAdmitted`; a revoked link is `LinkGone`.
- **`backups.rs`.** Backups to the vault (blinded passes), a folder and an S3 bucket on
  `RustFS`. A mistyped key is refused. A new phone restores from the vault: the account is
  recovered as its main phone, the chat, messages and profile come back, and it writes to and
  hears from a contact. The folder's and bucket's backups open too. The transfer moves the
  account to another new phone once both show the same digits.
- **`plans.rs`.** The real api, delivery and billing, with no payment provider configured:
  - the plan reads Free, and themes beyond the default are refused;
  - checkout and renewal are refused in plain words;
  - a seat is made, joined, read as "nothing yet", removed, and read as gone;
  - a seat filled with a plan token issued as billing issues one is claimed: Plus at once,
    the server's own read agrees within its poll, a retried claim is no error, and a theme is
    allowed;
  - support tickets open (with and without the account), read and close;
  - the invite link and codes.
- The content relay and previews are tested in `services/proxy/tests/content.rs` and the
  session's `preview.rs` (D-0222).
- `tests/common` holds what the tests share: a small `Phone` helper, the waits, and `listed`,
  the retry for the api's directory window (below).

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
say so. It now builds `songbird-billing` beside the api and delivery for `plans.rs`, and runs
clippy and the tests with `--features dev-tls` too.

## Checks run for this commit

| Check | Result |
| --- | --- |
| `cargo test` in `crates/songbird-ffi` against the compose stack (this Mac), on 93382de | all pass: unit 3, `backups` 4.3 s, `call_links` 12.6 s, `group_admin` 12.5 s, `linking` 14.5 s, `plans` 5.0 s, `services` 6.9 s, `two_cores` 9.3 s |
| `cargo test --features dev-tls --test dev_tls` | 2 pass: the stack over TLS with a pinned CA, and a core reaching the running LAN backend (`scripts/dev-app-backend.sh --lan`) |
| `cargo test -p songbird-session` | 88 passed |
| `cargo clippy --all-targets -D warnings` in `crates/songbird-ffi`, with and without `dev-tls` | clean |
| `cargo clippy -p songbird-session --all-targets -D warnings` | clean |
| `cargo fmt` (session, ffi, tests) | clean on every file this branch touches |
| `boltffi generate swift` | generates; the plans, family, support and invite calls are there |
| `SONGBIRD_DEV_BACKEND=target/dev-tls scripts/build-core.sh ios dev`, `xcodebuild` for the simulator and for the iPhone (signed, team 69QGT49729) | built |
| iOS simulator (iPhone 18 Pro) | **Ready**: `PHX-M2/ios-simulator-core.png` |
| The owner's iPhone 16 Pro Max (iOS 27.2), through VMPal | **Ready**, read from the screen's tree; no crash reports: `PHX-M2/iphone-core.jpg` |
| The owner's iPhone 18 Pro Max, through VMPal | installed and launched, no crash reports; VMPal's screen runner stopped answering, so the screen wasn't read. The owner asked for the other iPhone instead |
| `SONGBIRD_DEV_BACKEND=target/dev-tls scripts/build-core.sh android`, `gradle assembleDebug` | built |
| Android emulator `songbird-pixel` | **Ready**, no crash in logcat: `PHX-M2/android-emulator-core.png` |
| `apps/ui` (NSH) | unchanged; `cargo check` passes |

## Not verified, and why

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
- **One unexplained 400 on unblocking.** In one full run, `DELETE /v1/blocks` answered 400 in
  `group_admin`. Nothing in the api's auth path answers 400, and the body is well formed. It
  didn't happen again in the next five runs of that test or two full runs. The core returns
  only the status, so the answer's body wasn't kept. If it comes back, the next step is to log
  that body.
- **A paused upload resuming** is unit-tested. The stack test can't drop one device's
  connection, so resuming after a real reconnect isn't covered there.
- **The server's system notices are off in the core**, as they were in the NSH app. The session
  opens app-core with no system key, so `DeviceListChanged` and "key packages low" are dropped.
  Linked devices still notice new devices through messages and device mismatches (D-0218).
  Pinning that key belongs with the release keys (GAP-10).
- **The payment providers' own paths** (Mollie, the App Store, Google Play) aren't run on the
  stack. They need sandbox accounts, and their webhooks need public URLs. `plans.rs` covers
  everything after a payment: tokens issued as billing issues them, redeemed and sealed into
  seats.
- **The transfer on phones.** `backups.rs` runs it between cores on this Mac. On an iPhone it
  needs the local-network usage description first (M3).
- **A records edit made right after registration** can wait for the 30-second sync period
  before it reaches the server. Backups sync first, so they don't depend on it. Syncing on the
  first edit is a follow-up.
- **Passkey linking** is built (`link_passkey_challenge`, `link_with_passkey`), but the stack
  test covers only the PIN. A passkey needs a platform authenticator, so M3 tests it on the
  phone.

## The §15 gaps: closed in M2, left, and why

The owner's direction, relayed by the PHX coordinator: every gap in `PHX-features.md` §15 is
really implemented, never mocked. M2 closed the ones the core can close by itself.

**Closed in M2:**

| Gap | What the core does now | Where |
| --- | --- | --- |
| GAP-16 | events, shared contacts and places go in direct chats and groups; non-text messages forward; event answers (RSVPs) reach everyone, each person's last answer counting | `conversation.rs`, D-0217 |
| GAP-18 | the pinned list beside the pin mark | `conversation.rs` |
| GAP-21 | a reaction to your message makes a notice, under the notification rules | `notify.rs` |
| GAP-22 | moderators and above delete others' group messages for everyone; recipients check the role | app-core, D-0216 |
| GAP-3 | auto-download for photos, audio, video and documents, by Wi-Fi or metered link; Security notifications, with the lines that can't be switched off | `autoload.rs`, `security.rs`, D-0218; the IP setting dropped per D-0177, D-0220 |
| GAP-24 | upload progress per file message, paused offline, resumed on reconnect or on request | `uploads.rs`, D-0219 |
| GAP-2 | link previews fetched through Songbird's content relay (the owner's choice), TLS end to end with the site; recipients never fetch | `preview.rs`, `songbird-proxy` content mode, D-0222 |
| GAP-8 | chat themes beyond the default need Plus, checked against the plan the core last read | `chats.rs`, `plans.rs`, D-0225 |
| GAP-7 (part) | backups to Nextcloud (`WebDAV`) and any S3 bucket, beside Songbird's vault and a folder | `backup.rs`, D-0224 |

**Left for M3 and later, and why:**

- **GAP-4, decrypting in the NotificationService.** A push is one constant wake-up with no
  content (D-0036), so the extension has to fetch from delivery and decrypt from the store it
  shares with the app. That needs the App Group and the extension target (GAP-12), the owner's
  Apple steps. Those wait until the app is built. The core side (a short headless pass with no
  views or calls) belongs with that work in M3.
- **The screens' work in M3–M5:**
  - GAP-17: mention autocomplete. The core has the text and the members;
  - GAP-19: opening a location;
  - GAP-20: picking a group photo;
  - GAP-25: the starred page;
  - GAP-26: the emoji keyboard and swipe actions;
  - GAP-11: recording video, the camera screen's work;
  - GAP-12: entitlements (M3);
  - GAP-13: Android's `ConnectionService` (M4);
  - GAP-5 and GAP-14: the desktop (M5).
- **GAP-7's cloud drives** (iCloud Drive, Google Drive, `OneDrive`, Dropbox) need Songbird's
  own sign-in with each service: the owner's OAuth apps, and iCloud's container in the App
  Group (GAP-12). The core lists them with that reason (`backup_place_unavailable`).
- **Product and release questions, not code:** GAP-1, GAP-6, GAP-9 and GAP-10.
- **Already done or not PHX's:** GAP-15 was fixed in M1's call controller. GAP-23 is the NSH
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
- **Security notices.** Show `CoreEvent::Security` at once: `NewDevices` as "A new device was
  linked to your account. If it wasn't you, remove it in Linked devices." and `KeyLogFork` as a
  problem banner (the NSH app's words, `apps/ui/src/backend/chat.rs`, `show_notices`). Draw
  `ConversationView.security` lines among the messages by `at_ms`, centred like other system
  notices (MSG-7).
- **Media.** Call `set_metered` at start and whenever the link changes (Wi-Fi or not), so
  auto-download follows the settings. Draw the upload ring from `upload_lists`: `sent`/`size`
  for the file going now, `file` of `files`, and Paused with Resume (`resume_uploads`) while
  `paused`.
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
- **Phones reach the Mac's backend over development TLS (D-0221).** Run
  `scripts/dev-app-backend.sh --lan`, then build with
  `SONGBIRD_DEV_BACKEND=target/dev-tls scripts/build-core.sh ios|android`. The shells take
  `SongbirdCore.devConfig(...)` before Songbird's servers; a build without `dev-tls` answers
  `nil`. The CA stays in `target/dev-tls`, never committed, and certificates last 30 days.
- **Previews.** The composer calls `link_preview(text)` as the text changes and shows the card;
  `send_text` sends the same card. Nothing is fetched with "Link previews" off or a censorship
  proxy set.
- **Backups and the transfer.** The settings screen reads and writes `backup_settings`, shows
  `backup_states`, and greys out the places `backup_place_unavailable` names, with its reason.
  Onboarding offers "Restore from a backup" (`restore_backup` with the recovery key) and
  "Transfer from your old phone" (`transfer_listen`, then the digits from `transfer_stages`).
  **The iPhone shell needs `NSLocalNetworkUsageDescription`** before the transfer runs there:
  the new phone listens on the local network and its code carries the address.
- **Plans.** Show `plan_states`. A theme picker offers themes beyond the default only on Plus;
  the core refuses them otherwise ("Chat themes come with Plus."). The store screens hand the
  core StoreKit 2's signed transaction or Play Billing's purchase token
  (`use_store_purchase`); desktop opens `checkout`'s page in the browser, then `renew`.
- **Build:** `scripts/build-core.sh ios|android`. After changing any FFI type or export, run
  `boltffi generate swift` (and kotlin), or the build stops on a stale descriptor.
