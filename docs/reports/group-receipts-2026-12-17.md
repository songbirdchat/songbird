# Group receipts, 2026-12-17 (D-0341)

The owner: "sent never becomes delivered when the other app is closed". D-0340 (PR #99) fixed it
for direct chats. Groups (MLS) sent no receipts at all; this adds them without telling the server
who wrote a group message.

## What was wrong

- A group message was saved with no delivered receipt queued or sent.
- Reading a group sent a read receipt addressed to the group's id as if it were an account; the
  device-list fetch failed and nothing went. Played receipts likewise.
- So group ticks stayed at one, and Message info listed every member under "Not delivered yet".
- `songbird_groups::tiers` described group receipts (primaries only above 32 people) that no app
  used.

## How others do it

- **WhatsApp:** two ticks once every member received it, blue once every member read it; Message
  info lists "Read by" and "Delivered to" with times (faq.whatsapp.com/665923838265756).
- **Signal:** each member sends a sealed-sender receipt to the author's devices. The server can't
  see who sent a receipt but sees where receipts go: seconds after a group message, receipts
  converge on its author. Brigham and Hopper turn that into an attack ("No safety in numbers:
  traffic analysis of sealed-sender groups in Signal", arXiv 2305.09799).
- Songbird hides which member writes to a group (D-0331). Pairwise receipts would undo that for
  every message that gets them, so the server would learn more than today.

## What changed

Decision D-0341; PROTOCOL §5.6 and §6.10; THREAT_MODEL §3.18.

- **Receipts go into the group** (`crates/app-core/src/mls/receipts.rs`, new): a member's
  receipts are one MLS application message (`GroupReceipt`, content field 19), sealed under the
  group access key and silent. The server sees a group message from some member.
- **Each author's part is sealed to that author's devices**: one-time X25519 key, HKDF bound to
  group, sender, device and ephemeral key, ChaCha20-Poly1305. Other members see only that a
  receipt went; they cannot read who read what (read receipts stay author-only, D-0058).
- **Kept until sent**, as D-0340: queued in the store (`core.pending_group_receipts`) as a message
  is saved, read or played; sent with the 1:1 receipts 250 ms after a delivery, on connecting,
  and each minute. Network failures keep them.
- **Ticks wait for the audience** (store schema 18, `audiences`): the members when it was sent,
  less those who left (a commit settles the last 200 messages again); nobody who joined later.
- **Groups up to 32 people only**; none above, none in channels (each receipt reaches every
  member device: about n times the envelopes of pairwise receipts, D-0341 §5).
- **A 1:1 receipt moves only a message in the sender's own chat** (before, any message id).
- **Apps:** `GroupInfo.receipts` / `GroupDetails.receipts`. Message info on iOS, Android and
  desktop already had WhatsApp's layout (Sent, Played by, Read by, Delivered to, Not delivered
  yet) and now gets real data; for a large group or a channel it says "Groups of more than 32
  people and channels don't send receipts."

## Tests

- Core (`cargo nextest -p songbird-app-core -p songbird-groups -p songbird-content
  -p songbird-session`): all pass. New: `only_the_authors_device_opens_its_part` (another
  device, another sender or another group can't open a part), `a_batch_names_each_kind_once_
  for_its_author`, `group_receipts_round_trip_once_each_and_bounded`,
  `group_ticks_wait_for_the_audience_and_not_for_who_left_or_joined`,
  `a_group_receipt_opens_as_one` (content), the tiers test. Clippy (`-D warnings`) and fmt clean.
- Stack (`crates/songbird-ffi/tests/group_receipts.rs`, new), passed twice: Ana, Ben and Cy in a
  group; Cy's app goes away (`go_offline`); Ben's message gets Ana's receipt but stays at one
  tick; Cy comes back, Ben gets two ticks; blue only after both read; Message info lists each
  member once; Ana can't read receipts meant for Ben. D-0340's `tests/receipts.rs` passes beside
  it. The ffi workspace's fmt and clippy are clean.
- Found by the stack test: `Content`'s oneof listed its tags by hand (`10 … 18`), so prost
  encoded the new body 19 but decoded it as no body at all. Fixed, and
  `a_group_receipt_opens_as_one` now checks a sealed content round trip.
- Builds: desktop (fmt, clippy, build), Android (`scripts/build-core.sh android`, then
  `gradle -p apps/android-native assembleDebug`) and iOS (`scripts/build-core.sh ios dev`,
  XcodeGen, `xcodebuild` for the simulator) all build.

### The test machine

The stack tests first failed for reasons outside the code: the Mac's disk filled twice, and the
podman VM's clock stalls (30 minutes behind within half an hour), which made RustFS refuse
requests (`RequestTimeTooSkewed`) and left the compose Iggy stuck ("metadata prepare queue is
full"). The VM's chrony now steps the clock whenever it is off (`makestep 1 -1`), but that did not
hold; the passing runs re-set the VM's clock every 15 s and used a private Iggy on port 47990.
The VM's clock needs looking at (a podman machine restart, or the libkrun clock source).

## Open

- Not tried on phones.
- Large groups show one tick. Pairwise receipts there are possible if the owner accepts the server
  learning who wrote; or revisit the 32-person bound with testers' load numbers.
- "Not delivered yet" in Message info lists current members, so someone who joined after the
  message is listed there (the ticks don't wait for them). Exposing the audience to the apps
  would fix it.
- Receipt parts have no forward secrecy against a later theft of the author device's identity
  key; they carry message ids and times only.
