# Mobile and service QA

Each row describes a journey in a specific client state, network condition
and relationship. The initiating platform comes first. A passing result covers
only the action recorded in its evidence.

| File | Purpose |
| --- | --- |
| [journeys.tsv](journeys.tsv) | Action and expected outcome for each journey ID |
| [scenarios.tsv](scenarios.tsv) | Platform, state, network and relationship combinations |
| [results.tsv](results.tsv) | Status and evidence for observed cases |

## Generate a test plan

Missing results appear as **NOT TESTED**. Generate the complete matrix first,
then filter by platform or journey to plan a device session.

```sh
mkdir -p target/qa
python3 scripts/qa-matrix.py > target/qa/matrix.tsv
python3 scripts/qa-matrix.py --journey AUDIENCE
python3 scripts/qa-matrix.py --open > target/qa/open.tsv
python3 scripts/qa-matrix.py --open --platform Android --journey LOCK
python3 scripts/qa-matrix.py --controls > target/qa/controls.tsv
```

The open list keeps failed, blocked and untested rows and adds the intended action and expected result. A partially verified feature may still need additional work even when its recorded action passed. Use the full matrix for those follow-ups.

The control index finds Swift views and Compose declarations, control references and gesture handlers by source location. It includes shared components, modifiers and conditional code. It can miss wrappers, runtime labels and custom drawing. Review each match on a running build. The generator rejects unknown statuses, duplicate keys, and missing evidence.

## Disposable mobile devices

The local journey runners restrict execution to dedicated test devices. Start
with fresh profiles and pinned loopback services. Never use a personal device
or copy raw instrumentation output into the evidence table.

| Runner | Accepted device names |
| --- | --- |
| [Android](../../apps/android-native/scripts/test-journeys.py) | `SongbirdJourneyA`, `SongbirdJourneyB` |
| [iOS](../../apps/ios-native/scripts/run-journeys.sh) | `Songbird-Journey-Primary`, `Songbird-Journey-Peer`, `Songbird-Journey-Linked` |
| [Local StoreKit tests](../../apps/ios-native/tests/LocalStoreTests.swift) | `Songbird-Store-Test` |

For Android, pass `--matrix` for scenario runs. The runner writes selected
results under `target/qa/android-matrix/` and keeps single journeys under
`target/qa/android/`.

## Repeat for each applicable entry

- [ ] Find the route from a supported starting screen. Check loading, empty, retry, success and failure. Test double submission and dismissal during the request.
- [ ] Exercise tap, hold, swipe, pinch, drag and keyboard where offered. Check Back, focus return, destructive confirmation, undo and cancellation.
- [ ] Check light and dark, increased text, RTL, reduced motion, narrow and wide layouts, safe areas, accessible names, order and announcements with VoiceOver and TalkBack.
- [ ] Repeat through permission refusal, grant, revocation, background, lock, termination, restart and upgrade. Check account changes and erasure.
- [ ] Compare sender, recipient and linked views with duplicates, conflicting actions, delayed delivery and expiry. Exercise reconnect and backend restart on isolated stores only.
- [ ] Record launch and frame timings without concurrent builds, CPU, memory, storage growth, traffic and energy. Retest long lists and large libraries under pressure.
- [ ] Use **PASSED**, **FAILED**, **FIXED AND RETESTED**, **BLOCKED** or **NOT TESTED**. Store the exact observed scope, build and evidence. Keep private keys, invites, recovery screens, raw service logs and identifiers out of the report.
