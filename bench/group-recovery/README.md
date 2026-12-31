# Private group recovery tests

Run from the repository root. Use disposable test services only. Never set the
test variables to a shared beta or production instance. The registry tests
create their own databases. The HTTP tests also need the stack variables from
the CI stack job for Valkey, job queues and RustFS.

```sh
sh bench/group-recovery/check-server.sh
cargo test --locked -p songbird-accounts --features private-groups --test registry_live private_log:: -- --test-threads=1
cargo test --locked -p songbird-api --test api_live anonymous_log_over_http
cargo test --locked -p songbird-app-core --lib signed_group_keys
cargo test --locked --manifest-path bench/group-membership/Cargo.toml --release --lib fresh_group_ -- --ignored --test-threads=1
```

Set `SONGBIRD_REQUIRE_SURREALDB=1` and `SONGBIRD_REQUIRE_STACK=1` in CI to
prevent silent skips. Set `SONGBIRD_TEST_SURREALDB`, `SONGBIRD_TEST_SURREALDB_USER`
and `SONGBIRD_TEST_SURREALDB_PASS` for the registry. Verify both fresh group tests
actually ran. The checks use upstream OpenMLS directly.
Set `SONGBIRD_GROUP_WALL_TIMER=1` for the native harness run to hold an attachment
completion for 61 seconds. This exercises the real timer with a simulated
upload callback before the cleanup sweep.

The [maintenance transaction](reset-beta.surql) is included in the disposable
registry test. It is never executed by the server, build or schema installer.
Read the [release conditions](../../docs/RUNBOOKS/private-groups.md#beta-reset)
before any maintenance. A passing database test alone does not authorize a reset.

## Default client and server

Use the FFI job's disposable stack environment, including SurrealDB, LiveKit,
the test credentials and the matching local WebRTC build. From the root run

```sh
cargo build --locked -p songbird-api -p songbird-delivery -p songbird-billing
(cd crates/songbird-ffi && SONGBIRD_REQUIRE_STACK=1 cargo test --locked --test private_groups)
cargo test --locked -p songbird-proto --lib private_group::rpc
cargo test --locked -p songbird-app-core --features private-groups --lib holding_an_invite
```

Check that the test printed `fresh_group_over_http_and_delivery ... ok`.
It exercises ordinary Core calls, including a direct contact exchange,
group creation, an offline post, a reply and another direct message.
Use the same default binaries for the group administration, receipts,
location, services, linking, history and backup tests. The old fixture
feature has been removed. The outage test stops only its own loopback
processes. It requires the queued sender to reopen after an addition,
decline one message and approve a different one. A pending file needs
separate approval. Both recipients must then download the original bytes.

It also verifies live foreground delivery, later addition of a third
participant without prior history, permission changes, eviction, readmission
and voluntary departure. Only the owner has prior contact with both other accounts. The other two
review and request each other’s missing keys before accepting the change.

A fourth account applies through a single-use link. Verify the owner cannot
admit the applicant after directory review alone. Exchange contact access,
approve, verify delivery and deny reuse. Verify an automatic link survives
promotion and demotion and admits a known contact. Run the private log
lifecycle tests against disposable storage for the registration retry and
conflicting use limit checks.

## Role changes and an offline reader

Run against the default disposable stack described above.

```sh
(cd crates/songbird-ffi && SONGBIRD_REQUIRE_STACK=1 cargo test --locked --test private_groups private_role_races_with_offline_reader -- --ignored)
```

This stops the third client, overlaps eight owner role changes with posts,
restricts posting to admins, and reopens the third client's existing store.
Both readers must have the eight message IDs in the original order, and
both members must be unable to post under the final policy.

## Disposable restore

Use only the disposable loopback stack above with SurrealDB 4.1.2 and
Python 3. From the repository root run

```sh
(cd crates/songbird-ffi && SONGBIRD_REQUIRE_STACK=1 SONGBIRD_GROUP_RESET_LAB=synthetic-only cargo test --locked --test private_groups -- restored_mailbox --ignored)
```

The test creates synthetic accounts. It stops its own processes, restores
the database into a new test database, seeds one obsolete entry there and
runs the scoped reset. It reuses the synthetic mailbox and service keys.
Verify waiting direct and private group messages plus both replies. Destroy the
disposable stack afterward. Never supply beta credentials or a beta dump.

## Physical iPhone and simulator

Use the Songbird Group Bench app and fresh synthetic accounts. The default
test above stays on loopback. For a paired run, build the same default service
binaries and prepare disposable dependencies as above. Pick a trusted private
Wi-Fi network. In the FFI test environment set `SONGBIRD_GROUP_TEST_ADDRESS` to the Mac's
private IPv4 address and `SONGBIRD_GROUP_TEST_DIR` to an empty temporary directory.
Keep storage and administration on loopback. From the repository root run

```sh
for triple in aarch64-apple-ios aarch64-apple-ios-sim
do
  cargo build --manifest-path bench/group-membership/Cargo.toml --target-dir target/group-bench-build \
    --target "$triple" --features device-session --lib --release --locked
done
(cd crates/songbird-ffi && SONGBIRD_REQUIRE_STACK=1 cargo test --locked \
  --test private_groups --features dev-tls -- serve_device_trial --ignored)
```

Build and install the Release scheme in `bench/group-membership/ios/SongbirdGroupBench.xcodeproj`
on both devices. Copy the generated public `trial.pem` into each test app's
`tmp/trial.pem`. Never install a system trust profile. The server writes the
host and ports to `address`. Append a comma and eight fresh random hex digits
to that file's contents in memory. Launch both apps using the same arguments
`--live "<address>,<suffix>" --private-groups`. Allow local networking. Keep both apps
in front. Check both `tmp/live-status` results for PASS. Repeat with a new
suffix and append `,reverse` to the argument to make the phone the owner.
Each run includes a single-use approval link after voluntary departure.
The owner checks membership before approving. The applicant rejoins,
receives another message and verifies reuse fails. The owner revokes the link.
Each client has a four-minute limit. Create an empty `stop` file in
`SONGBIRD_GROUP_TEST_DIR` to stop the server early. It exits after ten minutes.
Tear down the disposable stack. Do not copy any account or chat data.

For the three-client review test set `SONGBIRD_GROUP_REVIEW_SUFFIX` to eight fresh hex
digits before starting the server. It starts a disposable owner Core on
the Mac. Launch both test apps with the same suffix and a final `,review`
in the address argument. The first client becomes an incumbent and the
second gets a later invitation. They approve their synthetic key requests
through the Core API. Require PASS on both clients and in the server's
`review-result` file before writing `stop`.

## Physical sender during a membership change

Use the same isolated TLS stack and `serve_device_trial` command as above
with `SONGBIRD_GROUP_HELD_SUFFIX` set to eight fresh hex digits and `SONGBIRD_GROUP_REVIEW_SUFFIX`
unset. This mode requires a separate development client with the real
Requests screens and an isolated store. The ordinary benchmark has no
interactive Requests screen. Configure that client with the generated
addresses and test CA only. Keep the same store and keys through restart.

1. Register a fresh synthetic sender, wait for publication, set a profile
   and send a contact request to `host<suffix>`. The host accepts and creates
   Delivery. On receiving the invitation, send one more direct message to
   the host to indicate readiness.
2. Wait for the `offline` marker. The host stops its own test services.
   Send separate group messages `hold` then `retry` and confirm both are pending.
   Close the test app completely, then create the `resume` file.
3. Wait for `expanded`. The host restarted the services and the additional
   account joined. Reopen the same test app and review the unfamiliar member
   in Message and group requests. Stop retrying `hold` and approve `retry`.
4. Require the guest's reply and PASS in `held-result`. Both recipient
   histories must have exactly the approved sender post at verification.
   Create `stop` to end the run and tear down the temporary stack. A stopped
   or timed-out run without the result marker is inconclusive.

For the attachment variant, create an empty `attachment` file in the lab
directory before starting the host. Queue the same text `hold`, then a file
of 4,096 bytes all equal to 0x07 with caption `retry` instead of the second
text. Follow the same restart and review steps. The host checks both
recipients' downloads and the sender's posts in each recipient history. A development harness
can drive review through the Core API, which does not test the UI buttons.

## Offline reader and foreground cost

Use the full synthetic stack for the first command and the registry
environment above for the second. Run the tests separately. The paced
reader test checks the full ordered history after reconnect. The sweep
reports mean elapsed microseconds, per-read p95 and read body bytes.
It excludes network transport and phone energy.

```sh
(cd crates/songbird-ffi && SONGBIRD_REQUIRE_STACK=1 cargo test --locked --test private_groups private_backlog_does_not_hold_up_online_members -- --ignored --nocapture)
cargo test --locked --manifest-path bench/group-membership/Cargo.toml --release --lib foreground_cost_across_private_groups -- --ignored --nocapture
```

## Physical administrator and a second session

Use the same isolated sender bootstrap as the outage lab. Start the server
with a fresh `SONGBIRD_GROUP_ADMIN_SUFFIX` of eight lowercase hex digits. Leave
`SONGBIRD_GROUP_HELD_SUFFIX` and `SONGBIRD_GROUP_REVIEW_SUFFIX` unset. The owner creates Admin lab
after receiving the direct contact message and promotes the second account
after its direct readiness message. Wait for the `promoted` marker.

1. Open Admin lab, then Group info and Group permissions. Turn off Send
   messages under Members can. Leave the screen open.
2. The owner checks that change and the unchanged call setting, demotes the
   operator and writes `demoted`. Confirm that the controls become read-only
   without navigating away. Return to the group and check the composer is gone.
3. Create `check` in the lab directory. The owner verifies the policy
   before restoring it, posts a confirmation and writes `restored`.
   Send `test` from the device. Require `admin-result` to contain PASS
   and check that the phone displayed the right controls at each step.
   Create `stop` to end the lab. Only synthetic accounts are permitted.


## Fresh group through the mobile UI

Use the isolated administrator setup above with a new lab identity. Once
the host has accepted the contact request, keep it online. Use the separate
test app only. This check is independent of the demotion sequence.

1. Choose Chats → More options → New group. Pick the synthetic host and tap
   Next. Check that the details page opens with exactly one person selected.
2. Enter Cedar, select 24 hours, create the group and open it from the invite
   screen. Do not copy or share the link. Verify the two-person group, post
   `test`, wait for delivery, restart the test app and check for one copy.
3. In the synthetic account only, enable a temporary app passcode. Lock the
   chat. Check absence from Chats and search. Confirm Locked chats requires
   the passcode before showing the group. Restore both settings.
4. Signal `stop` to the host. Record UI observations separately. A stopped
   host is not evidence that the demotion sequence passed.
