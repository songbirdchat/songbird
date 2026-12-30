# A phone dies in the middle of changing a group's members

Status: **design 2 is built** since 2026-12-30, for everyone who is in the group already. Design 1 was
chosen and built on 2026-12-29 and stays for the people who are being added: they are invited first,
and the change is made second. The rules are in [PROTOCOL](../PROTOCOL.md) §6. The keys are sealed in
[keys.rs](../../crates/app-core/src/mls/private/keys.rs) and invitations go out in
[handout.rs](../../crates/app-core/src/mls/private/admin/handout.rs).

Why design 1 wasn't enough: it needs every member to take a sealed packet from whoever makes the
change. The service hands such a packet over only to someone who accepted its sender. So a change by an
admin who isn't your contact cut you off from the group. It was the same the other way round: a request
to leave, or for new keys, didn't reach an admin who had never accepted you.

What building it settled:

- **The higher keys** rest on each device's key in the group, as described below, and stay in the log
  for 30 days. Someone who takes an admin's unlocked phone in that time finds the current keys there
  anyway, and each change of members makes the ones before it worthless.
- **The size of an entry** hints at the number of devices that may do more than others. The places for
  them are filled up to the next power of two, and to at least 8.
- **Requests to the admins** go through the group's log too, sealed to the admins. The members see that
  someone asked for something, not what. Where only admins write, the others have a key that is good
  for such a request alone. The service then sees that someone asked, and that not everyone writes
  there.
- **A device whose mailbox refuses its invitation** doesn't block the change. It is invited later.
- **A message that takes the change's place in the log.** A removal is signed again for the next place.
  An invitation names the exact place, so an addition is made again and the new people get another.
- **An invitation to a change that was never made.** The app keeps it and shows the group only once the
  group's log says that the change was made.

## Why the group stopped

A member change happens in two steps: the change wins its place in the group's log, then the phone
that made it sends every other device a sealed packet over the one-to-one sessions.

- When someone is **removed** or a role changes, new posting, editing, adding, member and admin keys
  are made on that phone. Until the packets go out, nobody else has them. The server already accepts
  only the new keys, so not even another admin can post, repair or undo.
- When someone is **added**, the keys stay the same. The packet carries the signed list of devices.
  Other members wait for it, and the new person has no invitation.

`VOID` and `REPAIR` do not help with a removal: both need the current admin key.

## Design 1: hand out first, then change

The phone prepares the change, sends every packet, and submits the change only once the servers hold
all of them. A packet already names the hash of the change it belongs to, so a receiver keeps it until
that change appears in the log, and drops it if another change wins.

- **Who finishes or undoes:** nobody needs to. If the phone dies before the last step, nothing changed.
  If it dies after, everyone already has their keys.
- **Security:** no new power for anyone, and no old key stays valid. New keys exist on members' phones
  a moment before they count, and are worthless if the change loses. A removed person gets no packet.
- **Server:** no wire change. It sees sealed messages just before a change instead of just after.
- **Costs:** a change takes one more round trip. When two admins change the group at once, the loser's
  packets were sent for nothing. An invited person's app must check the log before it shows the group.
- **Left open:** a device whose mailbox refuses the packet blocks the change, or is left out and asks
  an admin later.

## Design 2: the keys travel inside the change

The log entry itself carries the device list and the new keys, encrypted: the posting key for all who
are still members, the higher keys for each admin's device.

- **Who finishes or undoes:** every member finishes for themselves by reading the entry.
- **Security:** the change and its keys cannot come apart. The higher keys then rest on each admin
  device's group key and stay in the log for 30 days, instead of using a one-time session key. Someone
  who takes an admin's phone within that time can open them; that phone holds the current keys anyway.
- **Server:** entries grow with the number of admins, so their size hints at it. Needs padding.
- **Costs:** a new entry format and new cryptographic code that needs a review. An added person still
  needs an invitation by mailbox.

## Design 3: another admin may finish or undo after a wait

The server keeps the previous admin key for a while. If no sign of the hand-out follows, for example
within 10 minutes, a change signed with the previous key is accepted.

- **Who finishes or undoes:** any admin from before the change.
- **Security:** the weakest. The admin key is shared, so the server cannot tell who signs. An admin who
  was just removed still has the previous key and could undo their own removal. A rule against this
  would need a signature per admin, which tells the server who the admins are.
- **Server:** stores old keys and learns whether each hand-out finished.
- **Costs:** the group still stands still during the wait, and a phone that comes back late must accept
  that its change is gone.

## The recommendation then

**Design 1**, because it told the server nothing new and reused the packets and checks that existed. It
missed that members of a group needn't know each other. Design 3 should not be built.
