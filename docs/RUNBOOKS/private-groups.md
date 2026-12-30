# Private groups v1 recovery

Preserve the last verified state and pending operations while diagnosing a
failure. The [group protocol](../PROTOCOL.md#6-private-groups-v1) defines how
clients verify log entries and membership changes.

For [local recovery tests](../../bench/group-membership/README.md#private-log),
use synthetic accounts and a fresh database. Never run drills against tester
data. The prelaunch format requires compatible builds, new groups and fresh
invite links. Existing beta records and queued operations have no automatic
conversion. Preserve local history before changing profiles.

| Symptom | Action | Stop condition |
| --- | --- | --- |
| Unknown write result | Keep the exact signed bytes. Check the winning slot and retry the identical write. | On conflict, fetch and verify the winning branch before preparing another operation. |
| Bad class, read hash, directory binding or signature | Retain the last verified checkpoint. Retry any missing directory proofs. Refuse to advance on invalid input. | Never promote a rejected provider snapshot or send from an unverified epoch. |
| Invalid add at the tip | An incumbent admin can sign a void bound to the exact winner, previous read hash and position. Verify the signed marker before consuming that slot. | An intervening write invalidates the target. Re-read before taking any action. |
| Invalid add followed by additional writes | Confirm the rejected operation locally. A current admin prepares a corrective membership commit from the last verified epoch, removes the offending member where appropriate and rotates every permission key. Sign the precise disputed slot and observed head with both authorities. | A racing write requires fresh inspection. Never cross an authority change or sign an unseen target. |
| Signed correction received | Verify both signatures, range, original digest if already observed, MLS operation, roster and read hash. Persist the verified branch and cursor. Treat the signed intervening range as quarantined. | Do not display quarantined messages, reuse their positions or claim delivery. Run delivery sync. Allow automatic resend only to the same devices or a subset with current grants. Require explicit review if a device or key was added. |
| Membership change asked for but not in the log | Its packets go out before it is written. Until then the group is as it was, and everyone can write. If the phone that makes it comes back, it goes on by itself. If it doesn't, any other admin can make the change. | Nothing has to be undone. Packets of a change that was never made open nothing. |
| Membership change made, one device without its packet | The device that made the change keeps the packet and tries again, at most an hour apart, for 30 days. The others read on. | Do not repeat the admin action or construct a replacement grant from stale keys. A second change waits for the first. |
| Pending voluntary leave | Connect a current administrator to verify the sealed self-removal proposal and publish the commit. Sync the departing device. | A local request disables sending. Only the verified removal closes access. |
| Rejoining after removal | Use a fresh Add. Preserve the client’s removal counters. | Reject earlier invitations even when a last-resort KeyPackage remains available. |
| Unfamiliar participant | In Chats open More options, then Message and group requests. Check the sender and listed accounts. If acceptable, choose Request these keys. Refresh the list for additional batches. | Opening the screen performs no directory request. The service can infer relationships from approved lookups. Leave it pending if unsure. Recheck locked chats and blocked senders if no request appears. |
| Missing current permission grant | Verify current directory membership. Obtain a fresh sealed grant for the exact device and MLS state from an authorized holder. | Keep writes requiring missing keys disabled. Never recover them from an older branch. |
| Missing entry past retention | The chat says that messages are missing. Choose Ask to be added again there and send the prepared note. An admin opens the member and chooses Add again. If the invitation doesn't reach the device, choose it again. | No jump to the current head, automatic restoration of old privileges or downgrade. |
| Interrupted or corrupt Welcome | Recheck policy and retry the identical reserved envelope. Verify the attachment before confirming its fetch. | A missing or expired object needs a fresh invitation. Do not send through the generic message class. |
| Sender review or expiry | In Requests, check the held preview and each account and device. Approve this send or stop retrying. Sync before deciding. If the audience changes, reopen the list. | Do not reset the 30-day deadline. A cancelled, expired or unauthorized draft becomes failed. Do not retry stale receipts or actions to a wider audience. |
| New link awaiting registration | Keep the creator online and let the outbox repeat the signed registration. The URL stays hidden until acknowledgement. | A retry must match all fields at the same revision. Do not clear the journal or replace a used link to force a retry. |
| Unfamiliar link applicant | An eligible inviter opens Message and group requests and reviews the claimed account before requesting keys. Ask the applicant to exchange contact access with the inviter via a direct request. | Never override a block or grant profile access from a lookup. Admin approval, when required, is a separate action in group details. |
| Link join pending | Sync an authorized inviter, verify the encrypted request, device signing key and group policy, then attempt one Add. Require a matching admin signature when applicable. | Discard a losing trial. Only the winner sends the reserved sealed Welcome after directory and recipient checks. Do not retry via an external commit. |
| Keys rotated or a correction landed | Keep current links, usage counts and eligible pending requests. Sync the new read and permission keys and obtain fresh approval for the winning revision. | Reject removed accounts on existing links. Replace an exhausted exclusion list explicitly. |
| Link revoked, expired or out of uses | Stop processing the handle. Sweep expired requests and links. For a reset, withdraw only the selected handle and distribute a fresh secret once the change wins. | Never re-register a consumed secret or restore old pending requests. |
| Refresh or departure waiting | Keep the local proposal and provider. Have an admin commit it, distribute the new permissions and verify the winning slot. Re-evaluate the exact leaves on a conflict. | Defer local device deletion until every group verifies removal. Transfer the last owner's role first. Clock rollback or missing directory history requires reconciliation. |
| Linked device removed, group removal pending | Confirm the signed account list was published. Keep the primary and an eligible admin online to sync. Verify the winning directory excludes the device before resuming sends. | Account access ends first. The device may still hold group keys. Keep the warning and local records through restarts. If the primary or an eligible admin cannot sync, resolve the membership with the owner. Never clear the marker by hand. |
| Call renewal refused | Stop media, sync the group, obtain a fresh room authorization and rejoin with a current ticket if still entitled. | Retire the old SFU room. A token deadline alone cannot prove that a stream stopped. |
| Lost wake or rotated handle | Read the log on reconnect. After verifying the revision, register a fresh randomized handle. | Missing notifications cannot establish that the group is caught up. Do not retry an obsolete registration. |
| Expired rows reappear after restore | Keep the experimental service isolated. Run the expiry sweep, check the 30-day read filter and reconcile the latest verified head before reopening. | Never serve an older head or expose raw keys, handles or group IDs in logs. |

## Beta reset

**Blocked until the replacement works through the actual apps.** No automatic
conversion, startup reset or deletion of local conversations. See [disposable tests](../../bench/group-recovery/README.md).

1. Verify the release candidate on a fresh isolated stack. Use the same binaries
   and feature sets intended for beta. Verify accounts and direct chats survive,
   new groups work across supported platforms, all participants receive messages
   after reconnect, removed users lose access, and no signed group lookup occurs.
   Repeat the [disposable restore](../../bench/group-recovery/README.md#disposable-restore) and the reset test. A partial client
   implementation or a dependency graph containing the old validator blocks release.
2. Confirm a maintenance window, stop writers, drain delivery and pruning, and
   prevent old clients from recreating groups. Verify the exact beta namespace
   and database out of band. Check for communities and pending work. Stop if any
   are present or if there is any uncertainty about the target.
3. Record only aggregate counts for old groups, private groups, accounts and
   direct delivery. Keep a recoverable encrypted backup under the existing
   retention policy. Never export member lists, credentials or message contents.
4. Only after these checks, run the reviewed transaction once with the verified
   namespace, database, positive count and explicit confirmation bound as
   variables. Any mismatch or error aborts the operation. Do not retry with
   relaxed checks. For an empty beta registry skip deletion entirely.
5. Verify the old registry is empty and the other counts are unchanged. Keep any old photo objects under the approved retention policy.
   The v1 service never opens them. Verify private service startup and repeat
   cross-platform creation and direct messaging before ending maintenance.
   If verification fails, keep writes stopped and restore in isolation. Never
   point older server binaries at the new registry after new writes begin.

The transaction cannot erase messages already delivered to phones, pending
opaque mailbox envelopes or previous backups. It does not erase communities.
