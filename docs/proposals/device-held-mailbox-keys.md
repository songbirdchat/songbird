# Stored messages that only the device can open

Status: **proposed**, built and tested in the [FoundationDB trial](../../trials/fdb-mailbox/README.md)
only. The server, the protocol and the apps are unchanged: today's key store stays until this is
decided.

## The promise today

Someone who takes the server's disks and keys cannot open a message that was delivered
([threat model](../THREAT_MODEL.md)). The Iggy mailbox seals each message with its own key and
destroys that key about a second after the ACK. This needs the key store, an owner for each part of
it, and copies on two more nodes. Until the ACK, the server can take its own seal off.

On FoundationDB, deleting a message is not enough: 50 of 50 deleted rows were still in its files
49 seconds after the ACK, when the test stopped looking (an idle server, one run).

## The proposal

The device holds the key, not the server.

1. Each device makes an X-Wing key pair (ML-KEM-768 with X25519, as our groups use) and gives the
   server the public half when it registers.
2. For each device a node starts a **chain**: one encapsulation to the public key, stored beside the
   messages. The secret it gives is in the node's memory only.
3. Every message is locked with the chain's next key. That key and the one before it are gone before
   the message is stored. After 1,024 messages a new chain starts.
4. A body that many devices share is sealed once, and its key is locked for each of them.
5. The device fetches the locked message and the start of the chain, and opens it.
6. When its mailbox is empty the device gives a new public key. The server answers the last `seq` that
   used the old one, and the device deletes the old key once that is acknowledged. The server refuses a
   further change while such messages wait, so a device never needs more than two keys.

The server's own seal stays around all of it, so someone with the disks alone learns less, and
someone who can write to them cannot slip in a message.

| Who has | Today | With this |
| --- | --- | --- |
| The disks and the master key, before delivery | Opens the seal, if the key store is among them | Opens nothing |
| The same, after delivery | Opens nothing, after about 1 s | Opens nothing |
| A node's memory as well | Opens what is waiting | Opens nothing stored before; what is stored later through those chains |
| An old copy of the disks, and later the phone | Opens nothing | Opens nothing once the phone has replaced its key |
| Control of a running server | Sees envelopes as they pass | The same |

"Opens" is about the mailbox's own seal. Inside is the end-to-end encrypted envelope, which the
server cannot read in any row.

## Other ways

- **Keep the key store and move only the messages.** The least change to the apps. Every node keeps
  secrets that must not be lost and must be destroyed, so owners, standbys and their failures stay.
- **A tree of keys in FoundationDB**, with one small root to destroy. The root needs a place that can
  really erase, and one writer at a time: the same problem, smaller.
- **Keys in Valkey's memory.** Losing it loses every message that waits, for up to 30 days.
- **X25519 alone.** 32 bytes instead of 1,120 for each chain. An old copy of the disks would then open
  to a future quantum computer, which today's symmetric keys do not allow.

This does not depend on FoundationDB: it would replace the key store on Iggy too.

## What it costs

Trial against trial, median of three rounds of 5 s
([hardware and setup](../reports/2026-12-30-server-latency.md)). No device had been written to
before a round, so the starts of the chains are included.

| Senders, recipients of each send | Before: p50 / p99, sends/s | After: p50 / p99, sends/s |
| --- | --- | --- |
| 1, one device | 1.06 / 2.31 ms, 895 | 1.10 / 2.33 ms, 729 |
| 64, one device | 6.04 / 17.1 ms, 9,905 | 6.05 / 18.8 ms, 9,764 |
| 1,024, one device | 66.9 / 111 ms, 15,292 | 79.6 / 130 ms, 12,809 |
| 16, 1,000 devices | 409 / 523 ms, 37 | 563 / 1,132 ms, 25 |

| Alone, on one core of this machine | |
| --- | --- |
| Server: start a chain | 49 µs |
| Server: lock 1 KiB | 0.7 µs |
| Device: open the first message of a chain | 35 µs |
| Device: open message 1,024 of a chain, just connected | 0.46 ms |

The device's side was not measured on a phone.

The start of a chain is 1,120 bytes, sent to the device once per chain; a message grows by 37 bytes, or 85
if its body is shared.

## What it does not hide

Someone with FoundationDB's old files, the master key **and** a device's ID can still see how many
envelopes it got, when, and how large they were, until the files are overwritten. Today the device and
`seq` of a delivered message are sealed as well, so this is a step back. Storing the hour instead of the
millisecond would blur it. Disk encryption with a key kept off the disk is needed either way.

## What the change needs

- **Registration:** a device gives its key before it can receive anything. A send to a device
  without one is refused; there is no unlocked fallback.
- **Delivery:** a stored message goes out locked, with the start of its chain. A message for a
  device that is connected still goes straight through.
- **After a lost connection** ([handover.rs](../../services/delivery/src/handover.rs)) the server reads
  a stored message to see when it came and whether people see it. Both have to be stored beside the
  lock. It then tells the device to look instead of sending the message again.
- **Apps:** keep the private key where the other keys are, open locked messages, and replace the key
  about once a day, when the mailbox is empty. Losing the key loses the messages that wait, as losing
  the session keys does now.
- X-Wing moves from `app-core` to `songbird-keys`, which both sides use.

## How it was tested

- [`unopenable.rs`](../../trials/fdb-mailbox/tests/unopenable.rs) copies every row before delivery and
  takes off every layer the master key opens: no message shows, and the device opens it. It also
  replaces keys while two nodes store, and restarts a node.
- [`lock.rs`](../../trials/fdb-mailbox/src/lock.rs) takes a chain's memory after a message and tries
  every key that follows from it: none opens the message. Memory from before the message does, so the
  attack is a real one.
- Four faults were put in on purpose (a used key kept, a copy the server can open, a key replaced too
  early, a chain for a replaced key), and each made a test fail.
- Our X-Wing and the `x-wing` crate open each other's secrets.
- [`files.rs`](../../trials/fdb-mailbox/tests/files.rs) looks for deleted rows in FoundationDB's files.

Not done: a review by a cryptographer, an app that uses it, and copies of a node's real memory (the
test reads the chain's state, not the process).
