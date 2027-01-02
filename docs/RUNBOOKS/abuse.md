# Abuse controls, moderation and appeals

Trust and safety staff triage abuse using the [signals in §14.7](../PROTOCOL.md#14-plans-entitlements-and-abuse).
Automated controls use metadata. A report carries no message by default. Moderators can read
only the messages a recipient chose to show, sealed to the offline moderation key.

## Layers

| Layer | Where | Default |
| --- | --- | --- |
| Registration budgets per IP range and deployment | `api` `[api.registration.throttle]` | Deployment configuration |
| **Escalating proof of work** | `api` `[api.registration.escalation]` | +1 bit (twice the work) at 3, 10 and 30 registrations from one range in the past hour; +1 for everyone at 300 across the deployment, +2 at 1,200; at most +4 |
| Message requests per sender, pair and recipient | the gate (`[…requests.limits]`) | 20 an hour (burst 10) per sender; 10 (5) per pair; 100 (30) per recipient |
| **New accounts** (their first 30 days) | the gate | 5 requests an hour per sender (burst 10: a new user's first ten conversations go through) |
| **Limited accounts** | the gate; `api` | 1 request an hour (burst 2); no new group invite links |
| Reports per reporter | `api` `[api.reports]` | Deployment configuration |
| **Suspended accounts** | the send path (delivery, `api`), `api` | no sends (reject 15 `Suspended`), no sender certificate, no new calls or call links; receiving, export, deletion and appeals work |

## Signals and thresholds (automatic, limit only)

| Signal | Counted | Threshold | Effect |
| --- | --- | --- | --- |
| A verified report by someone the account wrote to as a stranger (the server's stamp proves it, with or without a message shown; each reporter counts once per sender) | per keyed tag of the sender per day, 30 days | **5** different people in 30 days (`reports`) | limited 7 days (`limit_days`; reason `reports`) |
| A block by someone the account sent a **message request** in the last week | per keyed tag per day, 7 days | **5** such blocks in 7 days (`blocks`) **and** at least **20 %** of its requests in those days (`block_share_pct`) | limited 7 days (`limit_days`; reason `blocks`) |

- Contacts' and groups' messages can't be reported: the server never knew who sent them. A group of
  brigaders cannot trigger anything.
- Blocks by people the account never sent a request to count for nothing: a brigade of
  strangers cannot trigger anything.
- A new signal while limited extends the limit; once quiet for `limit_days`, it lifts by itself.
- An automatic limit never overrides or shortens a moderator's decision.

The numbers above are the public defaults, in `services/api/src/abuse.rs`. A deployment sets its
own in `[api.abuse]`, any or all of the four names in the table:

```toml
reports = 5
blocks = 5
block_share_pct = 20
limit_days = 7
```

- Anyone can read the defaults, so choose different numbers before a public launch. Keep them out of
  the repository, pull requests and tickets.
- `reports` and `blocks` must be at least 2: one person can never limit another. A misspelt name or a
  number out of range stops `api` from starting (`--check-config` finds it first).
- The 30 and 7 day windows are not settings: they follow how long the signals are kept.
- On the test server, put those lines in a file outside the repository and pass it once:
  `SONGBIRD_ABUSE_LIMITS=<file> deploy/dev-vps/deploy.sh …`. With Ansible, set `abuse_limits` (the
  same four names) in the environment's SOPS file. `api` reads them when it starts.
- People can still find some limits by trying: private numbers slow a spammer down, no more.

## Moderating

The moderation key is offline (`songbird-admin reports keygen`). On the moderation machine:

```bash
songbird-admin reports list --addr <registry> --namespace songbird --database songbird
songbird-admin reports open --key moderation.key --addr <registry> ...
songbird-admin moderation decide --key moderation.key --report <id> --action suspend --reason abuse --days 30 --confirm songbird/songbird --addr <registry> ...
```

- Decisions: `dismiss`, `limit --days N`, `suspend [--days N]` (without `--days`, until lifted).
- Reasons are categories (`spam`, `abuse`, `fraud`, `impersonation`, `illegal`): the account
  sees the category, never a moderator's words.
- Only reports with a message are listed. The others count as signals and leave nothing to read.
- A report queued in the earlier format may name a sender the server never saw: it can only be
  dismissed.
- A decision deletes the report. Undecided reports go after `retention_days` (30).
- Every decision is in the audit log with the report, the account, the action and the reason.

## Appeals

A suspended or limited account appeals through Help (a support ticket of kind `appeal` with the
account attached; [legal-requests.md](legal-requests.md#support-tickets)). The
moderator reads it with `songbird-admin support open`, reviews it with the decision's audit entry,
replies with `support reply`, then:

```bash
songbird-admin moderation show --account <hex> --addr <registry> ...
songbird-admin moderation lift --account <hex> --confirm songbird/songbird --addr <registry> ...
```

## Failures

| Symptom | Likely cause | Action |
| --- | --- | --- |
| Many new users report "Too many requests" | A deployment-wide registration surge also slows nothing in messaging; check `young_sender_*` in `[…requests.limits]` | Raise the young budget; record why |
| Registrations slow for everyone | The deployment step (300 an hour) is reached | Expected during a flood; raise `global_step` if it is legitimate growth |
| Standings not applied on a node | The node's snapshot follower failing (logs: "entitlements reload failed") | Check the registry connection; standings apply within a second of a reload |
