# Notifications for private groups while the app is closed

Status: **approved and built** on 2026-12-29, as described here. The rules are in
[PROTOCOL](../PROTOCOL.md) §9.3 and what each party sees is in the [threat model](../THREAT_MODEL.md).

Building it showed two gaps the design had missed. Neither needed more on the wire or at a server:

- An app put away seconds after a change of members had lost its address and not yet left a new one.
  It now reads its groups and registers before it closes.
- The keys of a change can reach a phone after it has read the change. It then had nothing that made
  it look again. Now the arrival of the keys does.
- An app that was closed while it caught up sent its receipts before it left its address, and could run
  out of time in between. The address now goes first.

A release build stops until `config/testflight/push-public.hex` holds the push service's public key.

## What happened before

- An app learns of a new group entry only by asking the log while it is open and in front
  (`follow_private_groups`, every 2 seconds).
- The server can store sealed push addresses for a group (`WAKE`, `pg1_wake`), and the push service
  can open one and send to it (`private_wake::dispatch`). No app registers an address, and nothing
  asks for a send. Those are two ends without a middle.
- A phone woken for a one-to-one message does not look at its private groups either.
- Every member change deletes the group's addresses, so a closed phone would go silent after it.

## The design

1. **Register.** After each change it has verified, an app seals its push address to the push
   service's public key and registers it for the group's current revision, after a random delay of up
   to 30 seconds. The address is padded to one fixed length: unpadded, its length tells an iPhone from
   an Android phone. An archived or left chat registers nothing. (A muted one did too until B below.)
2. **Wake.** A new entry that is worth a notice queues one job per address. A job holds the sealed
   address and the hash it is bound to, never the group ID. Jobs start at random times within 2
   seconds, and an address gets at most two pushes for a burst: one at once and one at its end.
3. **Read.** The push is the same constant wake-up as for any message. The phone reads its groups,
   decrypts, and its own rules decide what shows.
4. **Silent entries.** Receipts, reactions to others, read marks and edits carry a "no wake" bit, as
   one-to-one messages already do. Without it, each receipt would wake every member.
5. **After a member change.** The addresses are deleted as now, but each first gets one last wake. The
   phone reads the change and registers again. Apple and Google keep an undelivered push for 24 hours,
   so a phone that was briefly offline is reached too.
6. **Before the 30 days end.** At day 25 the same last wake renews the addresses.
7. **Removed members** get that one last wake, then none: their address is gone and their read key no
   longer registers one.
8. **The sender** is not named to the server. Its open app shows nothing for a wake. Its other devices
   are woken, find their own message and show nothing.
9. **Expired tokens.** The push service forgets a refused address for as long as it runs. The stored
   copy goes with the next change, or after 30 days.

## What each party would newly see

| Who | New | Not visible |
| --- | --- | --- |
| API and registry | How many devices of a group want notifications, and when each registers. The network address of a **closed** phone when it reads a group after a wake. One bit per entry: worth a notice or not. | Which account or device an address belongs to, the sender, the text |
| Push service | That a batch of push tokens belongs to the same, unnamed group, and when that group is active | The group ID, names, accounts, the sender, the text |
| Apple, Google, a Web Push distributor | That several devices are woken within the same few seconds. Repeated often, this suggests that they share a group. | Which app chat, how many groups, the sender, the text |
| The jobs database (sealed) | How many wakes are queued, and when | Everything in a job |

The random delays make the last two rows harder to use. They do not remove them.

## What changes on the wire

- One flag byte on `POST` and `EDIT`: wake or not.
- `WAKE` accepts one fixed length only.
- A new sealed job in the push queue (internal).
- The push service's public key is built into the apps, beside the server names.

No new dependency.

## What stays imperfect

- If the last wake after a member change is lost, that phone has no address left. It looks by itself a
  few times a day (D below), but can't follow a change whose keys still lie in its mailbox. Keeping addresses across changes would fix this, but the server would need a lasting
  pseudonym for each member's device, and would see who is removed. Not recommended.
- An iPhone cannot drop a push. A wake with nothing to show repeats the last notice without a sound,
  as muted chats do now. Apple's notification filtering entitlement solves it; Apple must grant it.
- A group has at most 1,024 addresses. Devices past that are not notified.
- Reactions don't wake a closed phone.
- A server of one's own has no push key in the app, so its groups don't wake closed phones.

## Decided on 2026-12-29

Three limits remained after the first part: reactions and a muted group's calls, computers, and a lost
last wake-up. Two more concerned other mail: story replies, and what arrives as an app closes. The
maintainer approved **B to G**, which are built as described here, and declined **A**.

| | What it does | What is newly seen, and by whom | Cost to the person | Decision |
| --- | --- | --- | --- | --- |
| A | A reaction wakes phones | The api can't be told whose message it is without learning which address is the author's. So every reaction would wake **every** member's phone. The api, Apple and Google would see many more wake-ups, and through them when a group is lively | Battery on every phone, for something only one person wants to know | **Declined.** It shows at the next wake-up |
| B | A muted group's call rings a closed phone | A muted group leaves an address like any other, and the phone decides by itself to stay quiet. The api sees one more address per muted phone and the network address of that closed phone when it reads. In exchange it can no longer tell that someone muted the group | More wake-ups for muted groups. On an iPhone each repeats the last notice without a sound, as muted one-to-one chats do, until Apple grants the filtering entitlement | **Built** |
| C | A computer shows group notices while its app runs in the background | The app reads each group about once a minute, at random moments. The api sees these anonymous reads, and so that a computer at that network address is on and follows that group | Notices up to a minute late. A call may be over before it is seen. Nothing when the app is quit | **Built** |
| D | A phone whose last wake-up was lost recovers by itself | The phone looks at its groups a few times a day, when iOS or Android lets it. The api sees a closed phone's network address read a group without a wake-up before it | Little battery. iOS decides when, and may not run it for an app that is rarely used | **Built** |
| E | A reply to a story wakes a closed phone, like any message | The envelope is no longer marked silent. The api and the push service see one more ordinary wake-up. A story reply then looks like every other message, which hides more than it shows | One notice per reply | **Built** |
| F | The text field of `StoryResponse` goes away | Nothing. This is a change of the wire format: today's apps send no text there | None | **Built** |
| G | Mail handed to an app just as it closes still gives a notice | When a connection ends with mail it didn't confirm, and the device isn't back within a few seconds, delivery queues the ordinary wake-up. Delivery knows about that mail today. Apple, Google or the push service see one more ordinary wake-up, a few seconds after an app closed | None. Usually it is the notice the person expects | **Built** |

What building them showed:

- D first made no connection to delivery, so it couldn't fetch the keys of a change that waited there.
  The maintainer then approved one: a phone that looks connects **only when it lacks a group's keys**,
  at most three times for each change. Delivery sees when such a phone connects. It takes and confirms
  all mail that waits, and sends no receipts and nothing from its outbox.
- Until then, a phone that looked could send delivery receipts for what it had read. It no longer does.
- G covers mail with the server's stamp. A call's offer, or keys, handed over as an app closes don't
  bring a wake-up of their own, and a delivery node that crashes forgets its waits.
- Services that were stopping dropped the wake-ups they still held back. They now queue them first.

Not proposed, because each shows more than it is worth:

- **Pushes for computers.** They would add Apple's and Microsoft's services as parties that see when a
  computer is woken.
- **A lasting address per member** that survives a change of members. The server could follow one member
  through every change and see who was removed.
- **Sending the last wake-up again.** The server would have to keep addresses it is meant to forget.
- **A separate address for calls only.** The server would learn which entries are calls and which
  devices mute the group.
