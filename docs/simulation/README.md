# The delivery simulator

One engine in Rust runs Songbird's delivery decisions against simulated people, networks and
stores. It runs in three places: on the [website](../../apps/site/), natively for campaigns of
random runs, and in a private lab that keeps the results.

| Task | Command |
| --- | --- |
| Check everything in the simulator | `cargo xtask sim verify` |
| Build and open the website | `cargo xtask sim site --open` |
| Open the lab | `cargo xtask sim lab` |
| Run one scenario | `cargo xtask sim run --scenario lost-ack-one-copy --seed 4207 --trace` |
| Run random workloads | `cargo xtask sim campaign --profile pr --seeds 1000 --jobs 4` |
| Play a failure again | `cargo xtask sim replay --bundle target/sim/<name>.sbr` |
| Make a failure smaller | `cargo xtask sim minimize --bundle target/sim/<name>.sbr` |
| Compare native with WebAssembly | `cargo xtask sim compare --scenario platform-change --targets native,wasm` |
| Compare the model with the real services | `cargo xtask sim integration` |
| Run the real suites on the local stack | `cargo xtask sim integration --profile disposable` |

`verify`, `compare` and `site` need the `wasm32-unknown-unknown` target, the `wasm-bindgen` version
in `Cargo.lock` and Node 22. They fail when one is missing.

## What is real and what is modelled

The website shows this list for the build it runs, under "What's running?".

| Part | In the simulator |
| --- | --- |
| Delivery cursor, acknowledgement rules, message status and receipts, frame codecs, retry and backoff decisions, ring deadline, group receipt rules | The production source, compiled for both targets |
| Mailbox, group log, router, connections, attachments, push, media | A model of the interface, with faults at named boundaries |
| Encryption | Not simulated. An envelope is an opaque reference; there is no pretend ciphertext |
| Sound and pictures of a call | Frames counted by time. No content |

The production code comes from [`delivery-rules`](../../crates/delivery-rules/) and
[`chat-state`](../../crates/chat-state/), which `services/delivery`, `client`, `content` and
`session` use too. No production crate depends on a simulator crate. The deliberate mistakes used
to test the checker are behind the `planted-defects` feature, which only the native runner enables.

## How a run works

- One seed gives one trace, on every target. Time is an integer in virtual milliseconds. Due work
  is ordered by time, then phase, then insertion. Maps are ordered, and each random choice has its
  own named stream.
- A run is a [scenario](../../tests/simulation/scenarios/): a world, commands with times, faults,
  how to finish, and what to expect. The parser refuses unknown fields and holds bounds on size,
  time and number of actions before anything is allocated.
- A fault acts at a named boundary, such as `before_mailbox_ack_apply` or `after_local_save`, and
  counts its hits. A fault that never fires leaves the run `inconclusive`, never `passed`.
- During the faults the safety rules are checked at every event. After them, what a device needs is
  repaired, and it must get what is stored for it within a time and event budget. In a third of
  the random runs one device stays broken to the end and the others have to go on.
- The [checker](../../crates/sim-checks/) reads only events. It works out for itself who should have
  received a message, and it doesn't use the shared production rules.
- A run ends `passed`, `failed`, `blocked`, `inconclusive`, `cancelled` or `unsupported`.

`verify` also plants eleven mistakes, one at a time, and fails unless the checker catches each. The
checker has 25 tests of its own with histories that are wrong on purpose.

## Reproduce a failure

1. A failing campaign writes `target/sim/seed-<n>.sbr`: the scenario, the seed, the build, the
   digest of the trace and the broken rule.
2. `replay` runs it and compares the digest. After a change of the engine it says that the versions
   differ instead of comparing.
3. `minimize` removes actions and faults, then shortens times, as long as the same rule breaks at a
   fault that still fires. The original stays where it is.
4. After the fix, put the smaller scenario in `tests/simulation/scenarios/`. The corpus runs in
   every `verify` and in the browser tests.

A trace of real services can't be replayed exactly. Those suites record their inputs and compare
outcomes.

## Publish a run

`cargo xtask sim export --public` writes one file with named fields only and refuses anything else:
unknown fields, long texts, addresses, tokens and the names of test people. Review the file, then
commit it under `apps/site/evidence/`. The build of the website checks it again; without a valid
file the reliability pages say that there is no published run. `export --check <file>` verifies the
digest of a published file.

```sh
cargo xtask sim verify --seeds 100000 --evidence target/sim/evidence.json
cargo xtask sim integration --profile disposable
cargo xtask sim export --public --evidence target/sim/evidence.json \
  --native target/sim/native.json --date 2026-12-26 --machine "2 cores, 8 GB, Linux" \
  --same-in-browser 30 --not-covered "Real phones" --out apps/site/evidence
```

## Limits

- No finite number of runs shows that something always works. A campaign of 100,000 runs without a
  failure bounds the chance of a failure in a random run of this kind at about 3 in 100,000 (95 %
  confidence). It says nothing about situations the generator can't produce.
- The model isn't the services. `sim_parity` plays the same actions through both and compares the
  outcome for the cases it lists; a case that isn't there hasn't been compared.
- A bug in a browser, an operating system, a radio or a real database can't show up in the model.
- A simulated crowd has at most 1,024 people, with one phone each. Load on real servers is the job of
  [`tools/loadgen`](../../tools/loadgen/).

## Differences of today's apps that the simulator shows

These are how the product works now. The website says so where a visitor would run into them.

- Wake-ups for group messages go to the phones that left an address for the group's current members.
  The rule `closed-phone-woken` says that a closed phone is woken for a message worth a notice, also
  one that was on its way as the app closed. It asks nothing of a phone whose own last wake-up was
  lost: that one looks by itself, and only the phone's system decides when. So a look is a command
  (`look`), and nothing in a run counts on one.
- An invitation that reaches an open connection just before the app closes, unread, wakes nobody. It
  is read at the next wake-up or when the app is opened. A delivery service that crashes forgets which
  mail it had just handed over.
- An app that is put away stays open until it has left its addresses, for two to eight seconds. If the
  network is gone for all of that time, right after a change of members, the phone closes without
  leaving its address. It then comes back like one whose last wake-up was lost.
- Computers get no wake-ups. One whose app is behind other windows (`background`) looks at each group
  every 30 to 90 seconds.
- Muting, stories and what a notice says are not modelled. The tests over real services cover them.
- In the world `notice-board` only one person writes. The others can ask that person to take a lost
  device out, with the key that is good for requests alone. The service's budget for requests and
  entries that don't open are not modelled.
- Every group exists from the start, and everyone in it has accepted the others. Making a group, an
  invitation that isn't accepted yet, and an administrator whom someone never accepted are not
  modelled. The tests of `app-core` and
  [`group_admin.rs`](../../crates/songbird-ffi/tests/group_admin.rs) cover them.
- A device that was away for more than 30 days misses a group's entries that have been deleted. When
  that is certain, the chat says that messages are missing, and nothing newer is read or sent until
  someone adds the device again. When it can't be known, the chat says that they may be missing.

## Clips and events

People on the website move because of an event. The table is
[`clips.ts`](../../apps/site/src/stage/clips.ts); times are in ms of virtual time. A clip with a
higher priority plays over a lower one, which fades to about a third. With reduced motion a figure
is held in one settled pose for at most 900 ms.

| Event | Clip | Contact | Ends | Priority | Not played |
| --- | --- | --- | --- | --- | --- |
| `submitted` | send | 70 | 620 | 5 | |
| `shown` | notice | 260 | 1,700 | 4 | For the author, and for a message that was there already |
| `opened` | read | 200 | 1,500 | 4 | When nothing was unread |
| `route_down`, `media_stalled` | lost | 420 | 2,600 | 6 | |
| `route_up`, `media_resumed` | back | 300 | 1,900 | 6 | |
| `send_refused` | refused | 240 | 2,100 | 5 | When the message waits for another try |
| `status` delivered or read | settled | 380 | 1,500 | 3 | |
| `call_ringing` | ring | 160 | 2,400 | 7 | |
| `call_answered` | answer | 180 | 1,300 | 7 | |
| `call_ended` | hangup | 200 | 1,500 | 7 | |

The same news twice within 60 % of a clip is one reaction. A pose is worked out from the time and
the recorded events, so pausing holds it and going back draws it again. `npx vite` in `apps/site`
and `/gallery/` shows each clip on each person at any moment, cut short by any other.
