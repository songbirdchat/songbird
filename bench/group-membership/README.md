# Group membership benchmarks

This disposable client harness uses Songbird's device provider and OpenMLS
0.9.2 with encrypted handshakes. All state is synthetic. No app group, push
entitlement, account registration or access to Songbird data. The default
phone tests stay offline. Only the explicit live mode connects to a peer.
Mac tests include a temporary TLS connection on loopback.

## Mac

From the repository root, run a smoke test and one optimized trial.

```sh
cargo test --locked --release --manifest-path bench/group-membership/Cargo.toml
cargo run --locked --release --manifest-path bench/group-membership/Cargo.toml
```

## Development iPhone

From the repository root, build the iOS library and Xcode project. Each function in [Meter.h](ios/Meter.h) accepts and returns a 32-bit unsigned integer.
Check all three exported symbols after changing BoltFFI or the crate name.

```sh
IPHONEOS_DEPLOYMENT_TARGET=17.0 cargo build --locked --release --lib \
  --manifest-path bench/group-membership/Cargo.toml --target aarch64-apple-ios \
  --target-dir target/group-bench-build
(cd bench/group-membership/ios && xcodegen generate)
```

Use the SongbirdGroupBench scheme with an Apple Development identity and a separate
bundle identifier. The default launch runs 18 add-only cases and writes `Documents/additions.csv`
after each case. Leave it in the foreground until all 18 complete.
Pass `--handshakes` to run nine handshake cases and write
`Documents/results.csv`.
Read the app's own result with Xcode or the following command using the
paired device identifier in `DEVICE`.

```sh
xcrun devicectl device copy from --device "$DEVICE" \
  --domain-type appDataContainer --domain-identifier chat.songbird.groupmeter \
  --source Documents/additions.csv --destination target/group-bench-iphone.csv
```


## Group histories on the Mac

Omit the strategy argument for the short handshake test.
For the size study, pass a strategy to the release binary. Each invocation
runs three independent trials at each of 8, 128 and 1,024 devices. From
the repository root, the following commands reproduce the complete CSVs
with Cargo and Python 3, using only the Python standard library.

```sh
(
  set -eu
  cd bench/group-membership
  cargo test --locked --release
  cargo build --locked --release
  export RAYON_NUM_THREADS=2
  mkdir -p target/history
  for s in cluster combined fixed focus four local maintenance mixed mixed_combined one_extra relay relay_local spread
  do
    target/release/songbird-group-bench "$s" > "target/history/$s.csv"
  done
  LC_ALL=C awk 'FNR == 1 && NR != 1 { next } { print }' target/history/*.csv > target/epochs.csv
  python3 summarize.py < target/epochs.csv > target/totals.csv
)
```

Only size is compared. Independent
strategies can run in parallel. The script checks sequence completeness,
membership counts and byte accounting before reporting per-trial totals.

## Role and availability benchmark

From the repository root, run the matched trials and verify the CSV with
the following commands. Each strategy uses fresh groups. For faster runs
on a multicore Mac the strategies can run in parallel in separate processes.

```sh
(
  set -eu
  cd bench/group-membership
  cargo test --locked --release
  cargo build --locked --release
  export RAYON_NUM_THREADS=2
  mkdir -p target/access
  for s in distributed early intermittent members members_half offline open open_half owner
  do
    target/release/songbird-group-bench "access-$s" > "target/access/$s.csv"
  done
  LC_ALL=C awk 'FNR == 1 && NR != 1 { next } { print }' target/access/*.csv > target/access.csv
  python3 check_access.py < target/access.csv
)
```

The harness calls the
existing Songbird permission matrix with synthetic accounts. The phone
app runs a separate, add-only selector. Production services are unchanged.

## Opportunistic additions

Only the standalone benchmark opts in to app-core's `benchmark-adds` feature.
The phone comparison covers the owner,
alternating availability and always-ready helpers. Run the same 18 cases on
the Mac from the repository root and compare the two files.

```sh
cargo run --release --locked --manifest-path bench/group-membership/Cargo.toml -- adds > target/group-bench-mac.csv
python3 bench/group-membership/check_adds.py target/group-bench-mac.csv target/group-bench-iphone.csv
```

## Local two-client trial

Use a Mac on
private Wi-Fi and an unlocked development iPhone. The simulator listens
for one connection. Each run uses new in-memory key pairs. Exchange only
the public DER files. Use the same private Mac address and unused high
port for both launches. Set SIM, DEVICE and ADDRESS locally.

Build the library for both targets by adding `--target aarch64-apple-ios-sim`
to the Cargo command above. Regenerate the project. Build and install
the Release scheme on both destinations. Run from the repository root.

```sh
set -eu
APP=chat.songbird.groupmeter
TMP=$(mktemp -d)
SIMDATA=$(xcrun simctl get_app_container "$SIM" "$APP" data)
xcrun simctl launch --terminate-running-process "$SIM" "$APP" --live "$ADDRESS"
xcrun devicectl device process launch --terminate-existing --device "$DEVICE" "$APP" -- --live "$ADDRESS"
```

Once both screens show "Waiting for peer certificate", exchange the
public certificates within four minutes. Allow Local Network access if
prompted. The launch argument and certificate are needed only for live
mode. On timeout, restart both clients and repeat pairing.

```sh
xcrun devicectl device copy from --device "$DEVICE" --domain-type appDataContainer \
  --domain-identifier "$APP" --source tmp/local.der --destination "$TMP/phone.der"
cp "$TMP/phone.der" "$SIMDATA/tmp/peer.der"
xcrun devicectl device copy to --device "$DEVICE" --domain-type appDataContainer \
  --domain-identifier "$APP" --source "$SIMDATA/tmp/local.der" --destination tmp/peer.der
```

After both clients finish, compare the recorded counts.

```sh
xcrun devicectl device copy from --device "$DEVICE" --domain-type appDataContainer \
  --domain-identifier "$APP" --source tmp/live.csv --destination "$TMP/phone.csv"
python3 bench/group-membership/check_live.py "$TMP/phone.csv" "$SIMDATA/tmp/live.csv"
```

## Cutoff and recovery

For the local sweep, use the ignored test below. For the matched study
use the two-client instructions above with `--study` appended to **both**
launch commands. The simulator accepts successive connections for
disconnection tests. Pair once, then wait for both completion messages.
Keep the temporary directory and variables from the live trial.

```sh
cargo test --locked --release --manifest-path bench/group-membership/Cargo.toml --lib intermediate -- --ignored
cp bench/group-membership/target/sweep.csv "$TMP/sweep.csv"
for name in cutoff faults; do
  cp "$SIMDATA/tmp/$name.csv" "$TMP/$name-sim.csv"
  xcrun devicectl device copy from --device "$DEVICE" --domain-type appDataContainer \
    --domain-identifier "$APP" --source "tmp/$name.csv" --destination "$TMP/$name-phone.csv"
done
python3 bench/group-membership/check_study.py "$TMP"
python3 bench/group-membership/check_study.py bench/group-membership/fixtures
```

## Anonymous read meter

Build the phone Rust library as above with `--features log-meter` and
relink the Release scheme before installing. Use an unused high port on
the Mac's private IPv4 address. Run the server from the repository root
in a separate terminal. It stops after 392 requests or four minutes.

```sh
mkdir -p target
cargo run --release --locked --manifest-path bench/group-membership/Cargo.toml --example reads -- "$ADDRESS"
```

Launch only the phone app with `--live "$ADDRESS" --meter`. Set PID to its
process ID. Start recording with the phone unplugged and the app in front.
Once recording, copy the public certificate from another terminal.

```sh
xcrun xctrace record --template "Power Profiler" --device "$DEVICE" --attach "$PID" \
  --time-limit 140s --output "$TMP/meter.trace" --no-prompt
```

```sh
xcrun devicectl device copy to --device "$DEVICE" --domain-type appDataContainer \
  --domain-identifier "$APP" --source target/reads.der --destination tmp/peer.der
```

After the app and recording finish, keep the raw trace local. The checker
exports only aggregate counts, durations, brightness and rates.

```sh
xcrun devicectl device copy from --device "$DEVICE" --domain-type appDataContainer \
  --domain-identifier "$APP" --source tmp/reads.csv --destination "$TMP/reads.csv"
xcrun xctrace export --input "$TMP/meter.trace" --toc --output "$TMP/toc.xml"
xcrun xctrace export --input "$TMP/meter.trace" \
  --xpath "/trace-toc/run[@number='1']/data/table[@schema='SystemPowerLevel']" --output "$TMP/power.xml"
python3 bench/group-membership/check_reads.py "$TMP/reads.csv" target/reads-server.csv \
  "$TMP/toc.xml" "$TMP/power.xml" "$TMP/summary.csv"
python3 bench/group-membership/check_reads.py bench/group-membership/fixtures/reads.csv
```

## Private log

Run from the repository root with a disposable SurrealDB 4 instance bound
only to loopback. Set `SONGBIRD_TEST_SURREALDB` to its host and port and
`SONGBIRD_TEST_SURREALDB_PASS` to its temporary root password in your
environment. The tests create synthetic databases and age or delete rows.
Never use a live instance. Stop the disposable database after testing.

```sh
export SONGBIRD_REQUIRE_SURREALDB=1
cargo test --locked -p songbird-accounts --test registry_live --features private-groups -- --test-threads=1
cargo test --locked --lib -p songbird-api -p songbird-proto -p songbird-app-core -p songbird-push -p songbird-accounts --features private-groups
cargo test --locked --release --manifest-path bench/group-membership/Cargo.toml --lib
cargo test --locked --release --manifest-path bench/group-membership/Cargo.toml --lib private_log_offline_admin -- --ignored
cargo test --locked --release --manifest-path bench/group-membership/Cargo.toml --lib three_devices_recover -- --ignored
```

The following two studies need no database. Compare the serialized
payloads with the reference data under `fixtures/`.

```sh
cargo test --locked --release --manifest-path bench/group-membership/Cargo.toml --lib sealed_welcome_sizes -- --ignored --nocapture
cargo test --locked --release --manifest-path bench/group-membership/Cargo.toml --lib private_transfer_sweep -- --ignored
python3 bench/group-membership/check_transfer.py bench/group-membership/target/private-transfer.csv
cmp bench/group-membership/target/private-transfer.csv bench/group-membership/fixtures/transfer.csv
```

For the separate restart drill run `sh bench/group-membership/restart.sh` from the root
with the SurrealDB v4 image and dependencies available locally. This starts
a new loopback container with a disposable on-disk database, records one
change, forces an immediate restart, verifies the same slot and retries the
same proof. The script stops its own container on exit. No host directory
is mounted. The benchmark uses an in-memory object service, a local mailbox
and a synthetic push provider. It never needs a provider token.

## Private group lifecycle

Use the disposable database and environment from [the private log tests](#private-log).
The following command runs all eight isolated private-log cases, including
sender recovery and the three [lifecycle scenarios](src/private_log/integrated/lifecycle.rs).

```sh
cargo test --locked --release --manifest-path bench/group-membership/Cargo.toml --lib private_log:: -- --ignored --test-threads=1
cmp bench/group-membership/target/private-transfer.csv bench/group-membership/fixtures/transfer.csv
cargo xtask server-fields
```

The membership test advances a local clock. The expiry test changes only
rows in its private synthetic database. The call test signs local tickets
without connecting to a media server.
