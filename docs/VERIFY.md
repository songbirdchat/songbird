# What still needs verifying

Collected on 2026-12-02 from `docs/DECISIONS.md` and the gate reports in `docs/reports/`, as of
`main` at 3973f04 (D-0188). Each item names where it is recorded. Some may have been checked since
without the record saying so: check before relying on an item being open.

Tick an item when it is verified, with the decision or report that holds the evidence. Remove it
only once that record exists.

## 1. On the phones

Two iPhones, plus the Android emulator or an Android phone.

**The app as it is now**

- [ ] NSH 0.7 screens on iPhone; the APNs token and the location prompt on iOS (D-0188).
- [ ] Android: camera preview, permission prompts, screen capture (D-0188).
- [ ] Groups: creation, and the group outbox (a message sent offline goes later, once). Needs the
      API's send stack (Iggy, delivery in cluster mode, `[api.send]`) on the test server (D-0187).
- [ ] Videos: playback and saving on a device (D-0185: "not done until videos are checked on a
      device").
- [ ] Voice notes recorded inside the packaged app on iOS and Android (D-0161).
- [ ] Calls on phones: mobile call media and the speaker route (`A2-no-mocks.md`). Call media
      verified on two iPhones, 1:1 and group: ringing from a quit app, verify codes, group naming,
      audio-only controls, the group ring cancelled (D-0189). Still open: the speaker route; a
      remote video tile left black after the track ends (D-0189).
- [x] Screen sharing from iOS (ReplayKit broadcast extension); the app and the extension need the
      App Group in their provisioning profiles (D-0180). Verified on two iPhones: started from
      More, received live, stopped from the app and from the system (D-0189).
- [ ] Face ID unlock; device secrets in the Keychain and the Android Keystore (D-0172).
- [ ] The iOS camera on a physical iPhone (`CAM-gate.md`).
- [ ] The Android code scan through JNI on a device (`CAM-gate.md`).

**Between two phones**

- [ ] Device linking, the PIN step included (`P09-gate.md`).
- [ ] Parental linking: three codes and the six digits (`P09-gate.md`).
- [ ] A backup moved to a new phone (`P10-gate.md`).

**Push** (deferred by the owner until the whole app is built)

- [ ] An APNs sandbox wake-up; VoIP and CallKit on a physical iPhone; FCM (`P08-gate.md`). VoIP
      and CallKit verified on a physical iPhone: a quit app rings and connects when answered from
      the banner (D-0189). Still open: FCM.
- [ ] Answering a call from the lock screen on iOS: with no window NSH starts no engine, so
      CallKit's answer can't join the call. Needs native code that runs the call without the
      engine (D-0189).

**Known bugs to retest**

- [ ] Android: the system Back on onboarding's "Scan this code with your phone" leaves the app
      instead of going back a page (D-0188).
- [ ] After a group fails to be created, the New group form still offers "Open group", which
      leads to "Chat not found" (found during D-0187's phone tests).

**Screens not seen on a phone**

- [x] ~~The settings motion inventory (`apps/ui/MOTION_settings.md`), frame by frame~~: went with
      the NSH app (D-0306); the native apps' screens are checked in `PHX-M3.md` to `PHX-M5.md`.
- [ ] Prompt 10's screens (`P10-gate.md`).

## 2. Here, with tests or tooling

- [ ] Retries against real 409 and 429 answers; the test stack raises the budgets, so none were
      met (D-0157).
- [ ] `PUT /v1/ephemeral/sealed` sent from the app, for presence and nudges (D-0160).
- [ ] Locked chats' usage counter against a live session (D-0162).
- [ ] Fuzz runs: `mls_wire` and `mls_commit`, written but never run (D-0066); `call_message` and
      `call_records`, waiting for the owner's go-ahead (`P07-gate.md`).
- [ ] Desktop notifications shown on screen on macOS, Windows and Linux (D-0098).
- [ ] A full app build on Windows ARM64, which needs `clang-cl` for `aws-lc-sys` (`CAM-gate.md`).
- [ ] A camera on the Windows and Linux desktop (D-0299); NSH's `apps/camera` went with it
      (D-0306), the portal and PipeWire question with it.
- [ ] A CI job for the desktop's own path crates (`apps/device`, `apps/recorder`, each its own
      workspace): test, clippy, deny, audit. The desktop job lints only `apps/desktop`; both had
      zero warnings at `PHX-M6.md`. (`apps/ui` and `apps/camera` went with the NSH app, D-0306.)

## 3. Blocked on the owner's accounts and registrations

- [ ] Google, Microsoft and Dropbox OAuth apps, so the cloud backup stores meet the real services
      (they pass only against emulators; the app says "Coming soon") (`P10-gate.md`, D-0119 §6).
- [ ] App Store Connect sandbox, Play Console licence testers and Mollie test mode, for real test
      purchases (`P11-gate.md`, D-0178).
- [ ] Passkeys on phones: the domain association files on `songbird.chat`
      (apple-app-site-association, assetlinks.json) and the Apple team ID (`A2-no-mocks.md`).
- [ ] Apple and Firebase registrations for push; production APNs and FCM keys created straight
      into SOPS (`P08-gate.md`).
- [ ] GIPHY's API key into SOPS, and acceptance of GIPHY's terms (`P06-gate.md`).
- [ ] Where alerts go: an SMTP relay, a ntfy topic or a Matrix room (D-0097).
- [ ] The Prompt 10 gate's approval, with its threat-model rows (`P10-gate.md`).

## 4. Before release

**Security**

- [ ] An external audit of app-core's cryptography, and a Tamarin or ProVerif model of the
      post-quantum ratchet step and the envelope (`A2-plan.md` §4).
- [ ] Prompt 12 (security hardening and verification). Its branch
      (`claude/p12-security-f5d816`) predates D-0135 and D-0136 on `main` and needs
      renumbering.
- [ ] Sealed sender on (D-0330): the apps send sealed, and the A2 gate and `two_cores` pass with
      it on, and the test environment has it on (`deploy/dev-vps/setup.sh`). Still to do: two
      phones showing `songbird_api_sealed_sends_total` rising, and Prompt 12's ProVerif model of
      sender anonymity.
- [ ] Sealed group sends (D-0331): the A2 gate passes with them, the healing included, and so
      does the FFI suite with `two_cores`. On 2026-12-14 an iOS simulator and an Android emulator
      wrote to each other in a group on the test server, both ways with the right authors
      (`songbird_api_sealed_group_sends_total` 4, refused 0). Still to do: two phones.
- [ ] D-0332 (the burst connection, sealed typing, Message info's sender row, the refusal notice,
      "Only send sealed"): the A2 gate (`typing_goes_sealed_and_a_sender_can_see_and_insist`) and
      the FFI suite pass, and the iOS, Android and desktop apps build. On 2026-12-14, with the
      server deployed to the test VPS, an iOS simulator and an Android emulator:
      - typing showed both ways in a group (`songbird_api_sealed_group_batches_total` 2,
        refused 0) and 1:1 (a sealed batch counted);
      - Message info said "Sender hidden" on both (group and 1:1);
      - with "Only send sealed" on, a nudge was refused with its explanation and nothing sent,
        and an ordinary message still went sealed;
      - from this Mac to the test server, a sealed request on a new connection took about
        215 ms; on the burst connection the first took the same and each next one about 45 ms
        (three rounds of ten).
      Still to do: two phones, the refusal notice against a misbehaving server (the A2 gate
      covers it), and a message request failing under "Only send sealed" on a device.
- [ ] Group typing says who (iOS, Android, desktop): the chat list and header say "Ana is
      typing…", "Ana and Bo are typing…", "Ana, Bo and Cy are typing…" or "Ana, Bo and 2 others
      are typing…", and the bubble shows the typist's avatar and coloured name where their
      message will land; with several typing, up to three avatars overlap, then "+N". On
      2026-12-14 the simulator and emulator showed one typist each way, and someone with no name
      stays "Songbird user 1a2b3c" rather than "Songbird". Still to do: three or more people typing
      at once (needs a third device), and the desktop bubble on screen.

**Prompts 13 and 14**

- [ ] Prompt 13: the 24-hour soak (D-0043), the RTO drill, and the load tests and benchmarks on
      the production host class (`P07-gate.md`, `P08-gate.md`).
- [ ] Prompt 14: the WhatsApp bridge's legal gate.

**Keys and secrets**

- [ ] Check the pinned Apple Root CA - G3 SHA-256 against apple.com (`APPLE_ROOT_G3_SHA256`)
      (`P11-gate.md`).
- [ ] Ship the deployment's token and support public keys in the app (`SHIPPED_TOKEN_KEYS`,
      `SHIPPED_SUPPORT_KEY`) (`P11-gate.md`).
- [ ] Generate the moderation key (`songbird-admin reports keygen`) and keep it offline
      (`P04-gate.md`).
- [ ] Into SOPS: the franking key, the requests secret, the moderation public key
      (`P04-gate.md`); `calls_secret`, `livekit_api_*`, `livekit_valkey_password` (`P07-gate.md`);
      the `[api.media]` secret (`P06-gate.md`).
- [ ] Registry users for `api` and `worker` other than SurrealDB's root (D-0100 §10).

**Names and certificates**

- [ ] The names under `songbird.chat` that serve clients and proxy links (D-0011, D-0046).
- [ ] `calls.` and `turn.`: public certificates and DNS, `turn.` on each host's second IPv4
      (`P07-gate.md`).

**Counsel**

- [ ] The GDPR Article 8 ages (`P09-gate.md`).
- [ ] VAT records, and the legal-request process (`docs/RUNBOOKS/legal-requests.md`)
      (`P11-gate.md`).

**Housekeeping**

- [ ] Pin the `rustfs/rustfs:1.0.5` image by digest (D-0035).
- [ ] Revisit the SQLite advisory ignore with the next OpenMLS release, by 2027-02-22 (D-0185).
