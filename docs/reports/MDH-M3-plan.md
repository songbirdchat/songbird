# MDH-M3 plan: group membership the server cannot read (D-0333 M3)

- Date: 2026-12-16
- Status: **approved by the owner on 2026-12-16** ("Approve the plan"), all five decisions at the
  end as recommended. Nothing is built.
- Builds after M2: it needs M2's anonymous connection, so it comes after native-app parity too.
- Decision: D-0333, milestone M3.

## The problem

Today the server is a *validating* MLS delivery service (D-0065 §1, D-0066). It parses every
commit with OpenMLS `PublicGroup` and keeps each group's ratchet tree. Every leaf names a device,
so threat model §1 says: "Anyone with the registry can tell which devices share a group".

The server uses that knowledge for:

| What the server does with the roster | Decision |
| --- | --- |
| Validates every commit, one winner per epoch | D-0066, D-0067 |
| Fans each group message out to the roster's devices | D-0067 |
| Authorizes commits, sends, metadata writes and links by role (a mirror of the roles extension) | D-0070 |
| Accepts only KeyPackages their device published | D-0074 |
| Proposes removing devices that left the directory (`grp_prune`) | D-0075 |
| Admits joiners by external commit with a link proof | D-0071, D-0076 |
| Keeps join requests naming the asking account (`grp_req`) | D-0071 |
| Disconnects removed members from group calls, by reconciling with the roster | D-0087 |
| Refuses adds by non-contacts when the account asks for that | D-0103 |
| Enforces a supervised child's "group approval" rule | D-0105 |
| Lists an account's groups in the GDPR export | D-0073 |

**Signal, for the bar.** Signal's server stores group membership as encrypted entries
(zkgroup), so a database copy can't read it. But each group message is a multi-recipient
sealed send with the recipients in the clear (the audit's finding 8). So Signal's server learns
the membership again at every send.

## The goal

1. A copy of the registry, a backup or an insider reading the database can't tell which devices
   or accounts are in which group.
2. No send, fetch or commit names its recipients or its sender's device.
3. Whatever the server stops enforcing, members enforce, and a malicious member can't break the
   group for more than one epoch.

What a live, actively malicious server can still learn is listed under "What remains".

## Options

**A. Pseudonymous MLS credentials; the server keeps validating.** Leaves carry a per-group
pseudonym instead of the device ID. *Not enough:*
- the server hands out each KeyPackage and then sees it in the Add, which links the pseudonym
  to the device;
- fan-out still needs a pseudonym → mailbox map, which is the same link one table away;
- external commits (link joins) must be public in MLS (RFC 9420 §12.4.3.2).

**B. Signal's zkgroup (anonymous credentials over encrypted member entries).** *Ruled out:*
- libsignal is AGPL-3.0, which `deny.toml` doesn't allow (D-0047);
- a port would be new cryptography of our own;
- it still leaves Signal's per-send recipient lists, unless we also do what C does.

**C. Recommended: encrypted handshakes, and capabilities instead of a roster.** The server stops
holding group state at all. It orders ciphertext by epoch, and checks capabilities derived from
the group's own secrets, as D-0331 already does for sealed sends.

## Design (option C)

1. **Encrypted handshakes.** Commits and proposals go as MLS `PrivateMessage`, whose clear header
   has only the group ID, the epoch and the content type. The server keeps the group ID, the
   epoch and the winning commit's hash; ordering is unchanged ("one winner per epoch"). OpenMLS
   (its core, D-0066) leaves the server, since it was there only to validate.
2. **A group log, read by capability.** Each group's messages and commits are stored once, in a
   log keyed by the group ID. Members read it over M2's anonymous connection, presenting a read
   key derived per epoch from MLS's exporter. The server keeps only the key's SHA-256 (as
   `grp.access` today), so fan-out and the roster go away. A removed member holds only old
   epochs' keys and reads nothing new.
3. **Role keys, not a role mirror.** For each role class that the server enforces today (commit
   members, add, edit info, post in a channel), the group derives a signing key per epoch.
   - Its secret goes only to that role's holders, inside the group.
   - The server stores the public keys.
   - A commit declares its class in MLS's authenticated data and is signed under that class's
     key; the server checks the signature without learning who signed.
   - Members check that the class matches what the commit does.
4. **Voiding a bad commit.** A member can claim the wrong class, which the server can't see.
   Honest members then refuse that epoch. The group's admin key signs a *void* for it; the
   server drops the commit and lets the epoch be taken again. A wrong `grp.access` hash
   self-heals the same way (D-0331).
5. **Welcomes as sealed 1:1 sends, with their own class.** The server sees "a Welcome for device
   X", never the group. This keeps two rules enforced on the server:
   - contacts-only adds (D-0103): a Welcome to such an account needs its access key, as any
     sealed send to a closed account does;
   - a supervised child's group approval (D-0105): a Welcome to such a child needs the parent's
     policy-key signature over the Welcome's hash.
6. **Wake-ups through sealed handles.** Each member device leaves, per group, a fresh sealing of
   its push registration under the push key (push registrations are already sealed). Each
   handle is a different ciphertext, so a registry copy can't link groups to each other. Only
   the push service, in memory, opens them.
7. **Departed devices pruned by members.** Leaves must update every 30 days, and members remove
   leaves silent for 60 days. A device that is removed or deleted removes its own leaves first.
   This replaces D-0075's external sender and `grp_prune`.
8. **Joins by link through a member.** MLS external commits must be public, so links stop using
   them.
   - The joiner's request is sealed to a key derived from the link: the server stores
     ciphertext, never the account (replacing `grp_req`).
   - A member's app admits the joiner with Add and Welcome. For links that need no approval,
     this happens automatically, on any member's next sync.
9. **Group calls.** Call tickets need the current epoch's read key, so a removed member loses
   access at the next ticket refresh. This replaces the reconcile against the roster.
10. **GDPR export.** The server can no longer list an account's groups, and the export says so.
    The app exports them from the device.
11. **Migrating existing groups.** Each group is moved to a new one by MLS `ReInit`, done by the
    first member online. The old `grp` row, its tree and its roles are then deleted.

## What stays, what moves

| Check | Today | With C |
| --- | --- | --- |
| One winner per epoch | Server | Server (unchanged) |
| Only members read and post | Server, from the roster | Server, by capability (read key, D-0331 key) |
| Commits by role | Server mirror and clients | Server, by role key; clients check the content |
| Contacts-only adds, a child's group approval | Server | Server, on the Welcome |
| Commit validity (tree, signatures, KeyPackages) | Server and clients | Clients; a bad commit is voided |
| Departed devices leave groups | Server proposes | Members, by leaf lifetime |
| Channel posters, rate class | Server | Server, by role key; the rate is per group, as now (D-0077) |

## What remains (for §6)

- **Per group, the server still sees:** the group ID, the epoch, the commit times, the log's size
  and its traffic, and how many wake handles it has (the device count).
- **A live server can still correlate timing:** which anonymous connection reads which logs, and
  which device wakes when a group gets a message. M2's random schedules blunt this but don't
  remove it. Signal's server needs no correlation, since it reads the recipients.
- **Communities** (D-0072) still link groups to each other, though not to devices. That's out of
  M3's scope.

## Risks to measure before building (in the M3a spike)

1. **OpenMLS's encrypted-handshake policy** with X-Wing, at 1,024 members: confirm it's
   supported, and measure validating commits on a phone, now done by every client.
2. **Battery and data cost of reading N group logs anonymously.** M2's numbers are the baseline.
3. **The void path under attack:** a member committing wrong classes every epoch. The admin key
   should stop it in one round.
4. **Joins needing an online member:** how long a join waits in practice, from the testers'
   groups.

## Milestones (each with a report and a gate)

- **M3a, spike:** items 1 and 2 of the risks above, on the owner's phone. The plan is confirmed
  or changed here.
- **M3b, the log and capabilities:** read keys, role keys, the void, sealed Welcomes, wake
  handles. New groups only, behind a group version.
- **M3c, joins and pruning:** link joins through members, opaque requests, leaf lifetimes, call
  tickets by epoch.
- **M3d, migration and removal:** `ReInit` of existing groups, then deleting `grp` trees, roles,
  `grp_prune`, `grp_req` and `grp_fanout`; OpenMLS removed from the server; §1 rows rewritten.

## Decisions for the owner (all five approved on 2026-12-16)

1. **Option C** (encrypted handshakes and capabilities) over A and B. *Recommended.*
2. **The server stops validating commits**, which reverses D-0065 §1. Members validate, and a bad
   commit costs at most one epoch (the void). *Recommended:* it's the only way the server stops
   seeing the tree.
3. **Link joins go through a member's app**, so an auto-approved link waits for any member to be
   online. *Recommended:* external commits would show the joiner to the server.
4. **Departed devices are pruned by leaf lifetime** (30-day update, 60-day removal) instead of by
   the server within seconds. *Recommended:* the server can't know who to prune anymore.
5. **Order:** M3 is built after M2 (it needs M2's anonymous connection), and M3a starts as soon as
   M2's gate passes.
