# MDH M1: the stored data matches the threat model, and usernames are keyed

- Date: 2026-12-16
- Decision: D-0333, "Less metadata than Signal". M1 was approved by the owner on 2026-12-16
  ("approve M1, M2 after parity"), with its changes to `THREAT_MODEL.md` §1.
- Branch: `metadata-m1`
- Status: **approved by the owner on 2026-12-16** ("Approve the gate"), with the §1 changes listed
  under "For the owner"

## Why

Nadim Kobeissi's source review of Signal (IACR ePrint 2026/3262, December 2026) found metadata
that Signal's server keeps beyond its public "two timestamps" claim. D-0333 checked each finding
against Songbird. M1 fixes what this server shares with Signal, and the places where the code
had drifted from the threat model.

## What was built

| Item | Before | Now | Where |
| --- | --- | --- | --- |
| Push registration time (Signal's finding 4: app launches to the millisecond) | `push_token.at` rewritten at every app start, in both databases; §1 listed no time | No time. Old rows lose theirs when the store opens, and the field no longer exists, so writing a time fails | `push_store.rs`, `lib.rs` schemas |
| Last use | Written at most once a day, but to the millisecond (§1 said "a day's precision") | The UTC day. The inactivity check counts that day through to its end, so no warning or deletion comes earlier than the period the user chose | `account.last_seen`, `gdpr.rs` |
| Creation times (Signal's finding 3) | `account.at`, `device.at` and `passkey.at` to the millisecond, for the row's life | The UTC day | `lib.rs` schema |
| Paid-level times | Floored to the day by every query (D-0127), not by the schema | The schema floors them too | `ent.at` |
| Usernames (Signal's finding 2: unsalted, cheap to test) | Rows and `account.username` held the client's hash, and `kt_v3` a second copy | Rows and the account hold `k·hash`, with `k` derived from `[api.usernames] secret`. The directory gets a per-account commitment `HMAC(salt, hash)`, so the hash is stored nowhere | `songbird-keys::username::StoreKey`, `api` `usernames`, `Registry::set_username`, `kt::username_commitment` |
| Rows from before | Not applicable | When `api` starts, before it serves, each username row is keyed in its own transaction, at most once. Its account's directory entry is republished with the commitment. Every minute after that, `api` keys any row an older instance wrote during a rolling deploy | `Registry::key_usernames`, `api` `main.rs` |
| Code and threat model can drift (how the push time went unnoticed) | No check | `cargo xtask server-fields`, a `ci` step. It covers every `DEFINE FIELD` in the five schemas (247 fields in 69 tables). Each table must name the §1 rows that allow it, and each time field must be marked day or exact, with day fields floored by the schema | `docs/server-fields.toml`, `xtask/src/server_fields.rs` |
| Deletion defaulting to a dry run (Signal's finding 6) | Already absent: the worker runs every sweep on a timer, with no switch | A test that pins this down: no dry-run or off setting is accepted, and the interval is 1 s to 1 h | `services/worker` `deletion_tests` |

### How times are kept to the day

The schema enforces it: `DEFINE FIELD OVERWRITE … VALUE time::floor($value, 1d)`. A query can
write `time::now()`, and the stored value is still the day. Rewriting a row applies the clause,
so one pass over existing rows (`UPDATE … SET at = at`) floors them. That pass is marked done in
`schema_step:d0191_days`, so it doesn't rerun at every start. All of this was tried first on
SurrealDB v4.0.1, the pinned version.

### What keying usernames does and doesn't hide

- **A copy of the database or a backup:** It can't test a guessed username against the username
  rows, and it can't map a username to an account, because both need `k`, which is never in the
  database or backups. The directory's commitments are salted per account, and the salt is in
  the database. So a thief who targets one account can test guesses against that account's
  commitment, one account at a time. Signal's unsalted table lets one guess be tested against
  every account at once.
- **A compromised `api`:** It holds `k` and can test guesses. This is inherent, because clients
  compute the hash from the name alone (D-0049).
- **Clients:** Nothing changes for them. Claims and lookups carry the same hash and proof as
  before, and lookup timing doesn't depend on whether the bytes are a valid point.

D-0333 originally promised that "a database or backup copy can no longer test guesses". That
holds for the username rows but not for the directory, which clients must be able to verify. The
decision now says so.

## Tests and checks run

On macOS (Darwin 27.2, arm64), against the compose stack (SurrealDB v4.0.1, Iggy, both Valkeys,
RustFS, WebDAV, LiveKit):

- `cargo clippy --workspace --all-targets --locked -- -D warnings`: clean. `cargo fmt --check`:
  clean.
- `songbird-keys`: `stored_values_are_keyed_unique_and_refuse_non_points`. Checks that values are
  deterministic, never the hash itself, unique per username and unlinkable under another key;
  that non-points and the identity are refused; that a zero key is refused; and that `Debug`
  redacts the key.
- `songbird-accounts` (live):
  - `times_are_kept_to_the_day_and_push_rows_have_none`: a database in the pre-D-0333 shape is
    opened, its times are floored, its push time is dropped, and reopening changes nothing.
  - `new_rows_keep_only_the_day`.
  - `push_store_rows_lose_their_time`.
  - `rows_from_before_d0191_are_keyed_once`: owned and held rows both move. Held names stay
    unclaimable. The directory gets the commitment. A second run keys nothing.
  - `kt_live`, updated to expect commitments.
- `songbird-api` (live): the username tests pass through keyed claims and lookups. That includes
  `keyed_lookups_take_the_same_time_whether_or_not_the_username_exists`.
- `songbird-e2e` `gate_p03`: the export, and inactivity. The inactivity test checks warnings a
  month and a week before, then deletion, with the day-level last use.
- `xtask`: the guard's own tests (each kind of disagreement is named), plus
  `the_repository_passes`.
- `songbird-worker`: `deletion_sweeps_always_run`.
- The CI live suites for the touched crates: see "Results" below.

## Results

These are CI's live suites, run on this Mac against the compose stack.

- `songbird-surreal`, `-mailbox`, `-e2e`, `-accounts`, `-akd`, `-billing`: 284 tests, 283 passed,
  1 failed.
- `songbird-api`, one test at a time: 93 tests, 91 passed, 2 failed, 1 skipped.
- `songbird-keys`, `xtask`, `songbird-worker`: all pass.

The three failures are the same one. Each is an attachment test that confirms a download from a
second loopback address (`127.0.0.2` and up):

- `gate_p06::an_encrypted_file_goes_up_in_parts…`
- `media_live::fetches_are_confirmed_and_the_last_one_deletes`
- `api_live::attachments_upload_exactly_and_go_after_the_last_fetch`

Each gets status 0 (the connection failed) where it expects 204. macOS configures only
`127.0.0.1` on `lo0`; Linux, where CI runs, accepts the whole `127/8`. `media_live` fails the
same way on `verify-checklist`, the commit before M1. None of the three touches what M1 changed.

## Open risks and limits

- **Backups.** Registry backups taken before this deploys still hold exact times and unkeyed
  username hashes. They expire on their schedule, at most 93 days later (§1, registry backups).
- **The directory's history.** `akd` is append-only. Usernames published before this deploys
  stay in its history as `HMAC(salt, kind || hash)`. That has the same per-account exposure as
  the new commitments, and it goes with the salt when the account is deleted.
- **`kt_v3` for a short while.** Until the worker's next publish pass (one sweep, 60 s by
  default), an upgraded account's `kt_v3` still holds the hash it last published.
- **Rolling deploys.** The Ansible rollout replaces `api` hosts in batches (`serial: [1, "25%",
  "100%"]`). While old and new instances run side by side, an old instance looks up the hash
  itself, so it misses keyed rows ("not found"), and it can claim unkeyed rows. New instances key
  such rows within a minute. The window lasts as long as the rollout.
- **No key rotation.** `k` comes from the same secret as the username-key pepper. Rotating that
  secret already invalidates every username key, so rotation is a planned operation, not
  supported yet. Rotation by `k'·k⁻¹` can be added without any client change.
- **Other exact times.** `docs/server-fields.toml` marks 33 time fields `exact`. Most are expiries
  the sweeps need. Some could be coarsened later, such as when a block, report or join request
  was made, or an avatar was replaced. M1 left them unchanged.
- **One undisclosed field.** `device.at`, the day a device was added, has been stored since
  Prompt 2 but was missing from §1. The device-list row now names it, at day precision, under
  M1's approval.

## For the owner

1. Approve the gate, including the §1 changes: the device-list row (the day added), the account
   creation day, the passkey registration day, the username row (`k·hash`), and the directory
   row (commitments).
2. Merging needs nothing else. No new secret: `k` comes from the existing `[api.usernames]
   secret`. On the next deploy, the times are floored and the usernames keyed automatically.

## Merged with `main` (2026-12-16)

- **Renumbered D-0191 → D-0333.** `main` had taken D-0191 for BoltFFI (D-0192 to D-0332 landed
  there since this branch started). The commits before the merge still say D-0191.
- **Two stores without a §1 row, found by the new check.** `main` added group photos (D-0240:
  `grp.avatar` and the `gavatar` table) and group access-key hashes (D-0331: `grp.access`)
  without §1 rows. Both rows are drafted in `THREAT_MODEL.md` §1, marked **waiting for the
  owner**, and listed in `docs/server-fields.toml`, so CI passes while the owner decides.
- **`gavatar.at` is written and never read.** It is listed as an exact time. Removing it, as
  M1 removed the push time, is the owner's call along with its row.

