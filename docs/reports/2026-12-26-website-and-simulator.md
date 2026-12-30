# Website, simulator and lab: what was built, run and left open

Base: `main` at `fabc86ab`, with these changes on top. Machine for every number below: a virtual
machine with 2 cores, 8 GB and no GPU, Linux 6.18. Rust 1.100.1 for native code and 1.97 for
WebAssembly, because the pinned 1.99.1 couldn't be downloaded there; continuous integration uses
the pinned one. Nothing was deployed.

| Launch | Command |
| --- | --- |
| Website | `cargo xtask sim site --open` |
| Lab | `cargo xtask sim lab` |
| Verification | `cargo xtask sim verify` |

## Results

| What ran | Result |
| --- | --- |
| `sim verify --seeds 100000` | 100,000 of 100,000 random runs and 30 of 30 scenarios passed; 7 of 7 planted mistakes were caught |
| Reach of the random runs | 68,994,632 events, 10,301 virtual hours, 88 of 90 kinds of event (`lagged`, `ack_refused` never came up), 11 of 11 kinds of fault, 32,988 runs with one device broken to the end |
| Speed | 298 runs a second on 2 threads, one process |
| Digest of all traces | `4abd9b14e238ab31408690ffdcaa2c36`, the same in three campaigns |
| `sim integration --profile disposable` | 17 suites, 788 passed, 0 failed, 3 measurements left out |
| In these: `calls-harness` | Real encrypted video through LiveKit 1.13.11. After a removal the member who stayed decoded 121 frames in 8 s, the removed one 0; a device with a wrong key 0 |
| `cargo clippy` over the workspace, warnings as errors | Clean, apart from one lint new in 1.100 on a line this work didn't touch |

Nothing failed in 100,000 random runs, so the chance of a failure in such a run is below about 3 in
100,000 with 95 % confidence. That holds for this generator only.

The services were the versions the repository pins: Iggy 0.10.0 on disk, RustFS 1.0.5, LiveKit
1.13.11 and SurrealDB 4.0.1, which ran in memory. Valkey was 7.2.14 instead of 9.1.3. In an earlier pass over another S3 server, 3 media and
all 8 backup tests failed; with RustFS they pass. `racing_registrations_never_exceed_a_codes_uses`
in `songbird-accounts` failed when the machine was busy and passed alone. This work didn't touch
that crate.

### In browsers

| Engine | Result |
| --- | --- |
| Chromium 159, `tests/site.py` | 21 of 21 |
| Firefox 162, `tests/engines.py` | 6 of 6 |
| WebKitGTK 2.52, `tests/engines.py` | 6 of 6 |

All 30 scenarios give the same bytes natively and as WebAssembly in Node. Played by the page to the
end, all 30 have the same trace digest in the three browsers. Against the native runner that is so
for 27: in `missed-call` and `switch-here` the page plays on for one more event, the closing of the
empty room, and in `lost-ack-one-copy` it repairs the fault 3 s after it struck, not at once.
`site.py` also covers the keyboard, touch sizes, reduced motion, 200 % zoom, a link that is
damaged, a page without WebAssembly, and that nothing a visitor types leaves the page.

| Measured in Chromium | Computer, 1440 × 900 | Phone size, processor 4 × slower | Aim |
| --- | --- | --- | --- |
| Largest paint | 156 ms | 308 ms | ≤ 2,500 ms |
| Layout shift | 0 | 0 | ≤ 0.1 |
| Engine ready, after scrolling to the live part | 758 ms | 1,170 ms | none set |
| Longest task at its start | 78 ms | 379 ms | none set |
| Frame, middle | 16.7 ms | 16.7 ms | none set |
| Frame, 95 of 100 under | 16.8 ms | 33.4 ms | 16.7 ms and 33.3 ms |
| Frames over 50 ms in 7 s of a group call | 0 | 6 | none set |

These are laboratory numbers from one idle machine that draws without a GPU, not field data. While
other work ran on it, the 95 of 100 rose to 33 and 50 ms. On a device that can't keep up, the
scenery is drawn less often first, then the people; time and controls keep their pace.
Compressed, the site is 72 KB of scripts, 18 KB of styles and 232 KB of WebAssembly. The home page
loads the WebAssembly only when a visitor comes near a part that needs it.

## The home page

The home page is about the messenger: what it does, encryption, backups in a place of one's own,
the open source, Europe, a comparison with Signal, WhatsApp and Telegram, the plans and common
questions. The simulator is one of its sections. What it says about Songbird is tied to a file of
this repository, and what it says about the others to [their own pages](2026-12-26-comparison.md).
The apps list iCloud Drive, Google Drive, OneDrive and Dropbox as backup places, but the core can't
use them yet, so the page says they come later.

## Found by this work and fixed

Each has a test that failed before.

| Where | What happened |
| --- | --- |
| `session/outbox.rs` | A group message that lost the race for its place in the log waited at least 2 s. It goes next at once |
| `session/groups.rs` | One's own group message showed Delivered on a linked device before a member had it |
| `session/outbox.rs` | One message that couldn't be sent held up everything behind it, for everybody |
| `delivery/session.rs`, `router` | An older connection whose sign-in came late replaced a newer one of the same device, and the app stopped for good |
| `app-core/store.rs` | A member's receipt didn't lift a group message out of Sending or Failed |
| `app-core/mls/private/client.rs` | After a long absence a group caught up 64 entries at a time, one batch per poll |

Found while the gaps below were closed, on 2026-12-29:

| Where | What happened |
| --- | --- |
| `app-core/messenger.rs` | A device linked moments ago could go silent for one's other device: the server didn't know it yet, and the phone threw away the session that its messages come on. Seen as 3 of 20 calls that didn't move to the new device, but it lost any message. 20 of 20 since |
| `session/groups.rs`, `group_wakes.rs` | A closed phone that was woken while the server failed for a moment took that for "nothing new" and showed nothing. It repeats the failed reads within the same wake-up |
| `session/group_wakes.rs` | An app closed right after sending had not left its address for wake-ups yet |
| `apps/ios-native` | A voice message went on recording after the finger lifted |
| Story viewer, all apps | A clip shorter than the moment that counts as a view was never counted |
| `apps/desktop` | Liking or answering a story could close the app |
| `apps/site` | Two new scenarios had no way in from the simulator, and turning the screen while a run was paused left the picture framed for the old shape. `npm run check` now finds a scenario that nothing plays |
| `apps/site`, demos | A demo got its height only as its run was ready, so on a slow phone the page jumped by up to 430 px. It has its height from the start |
| `tools/calls-harness` | The check of encrypted video stopped at its start on a Mac: a link flag was missing |
| `mailbox`, `push`, `e2e` tests | Tests that shared one queue finished each other's work, and a memory limit ignored how a hash table grows |

Found on 2026-12-30:

| Where | What happened |
| --- | --- |
| `app-core/mls/private` | A change of members by an administrator who isn't one's contact cut one off: the keys came as mail, and an account takes mail only from people it accepted. The change carries the keys now, so nobody has to be reached for it |
| `app-core/mls/private` | A request to leave, for new keys or for the end of a lost device reached only administrators who had accepted the one who asks. It is written in the group's log now, also in groups where only administrators write: there the others have a key that is good for requests alone |
| `app-core/mls/private/ask.rs` | Whoever left a group after their phone had asked for its monthly new key, and before an administrator answered, stayed in it: the administrator took the first request, and the phone knew only the second and couldn't follow the change. The last request counts now, and the phone knows them all |
| `app-core/mls/private/leaves.rs` | In a group where only administrators write, readers whom none of them had accepted were removed after 60 days: they couldn't ask for the new keys they were removed for lacking. Now they can ask |
| `app-core/mls/private/client.rs` | One open invitation kept a new group from being changed at all, for up to 30 days |
| Onboarding, both phones | It said that notifications never include messages unless one allows it. They do from the start, and it says so now, and where to hide them |
| `sim-core` | A phone put away twice in a row stayed "about to look" for good, in the simulator only |

PROTOCOL.md §2.3 now says which connection wins, §3.1 when a device's session is kept, and §9.3 how a
failed read after a wake-up is repeated: the same read, without a name, up to four times. None of the
fixes in these two tables shows a service a new frame or stored field. What the notifications for
groups added is in the threat model and in the field inventory.

## Open in the product

The simulator shows these and the website says so. They are decisions for the maintainers.

- ~~An app that is closed gets no notification for a private group's message.~~ Built on 2026-12-29
  ([how](../proposals/private-group-notifications.md)). Not yet seen on a real phone.
- ~~A device away for more than 30 days misses deleted group entries and isn't told.~~ Fixed on
  2026-12-27: the chat says so and offers the way back.
- ~~A group waits for the phone that changed its members if that phone dies before it hands out keys.~~
  Fixed on 2026-12-29, and since 2026-12-30 the change carries the keys itself
  ([how](../proposals/unfinished-member-change.md)).

What was left of the first point was decided and built the same day
([what and why](../proposals/private-group-notifications.md#decided-on-2026-12-29)), with three more
scenarios and one more planted mistake.

Checked again on 2026-12-30 with all of it: 43 of 43 scenarios, the same bytes natively and as
WebAssembly, 11 of 11 planted mistakes caught, and 100,000 random runs without a failure. Against the
real services 875 tests in 17 suites passed and none failed. Of 300,000 more random runs one failed, by a
limit the [simulator's description](../simulation/README.md) names: the answer to a request is lost
right after a change of members, and the app closes within two seconds.
[The published run](../../apps/site/evidence/2026-12-30.json) has the details.

## Gates

| Gate | State |
| --- | --- |
| Shared Rust in the browser, one source, native = WebAssembly | Met |
| Exact `lost-ack-one-copy` fixture: one hit, one copy, nothing left | Met, in the simulator and against the real programs |
| 14 asked-for experiments, each forkable | Met: 19 experiments over 43 scenarios |
| A mistake turns the check red | Met: 11 planted mistakes, 22 false histories |
| 100,000 random runs | Met, see above |
| Real services with the durable stores | Met on one machine with Iggy, RustFS, Valkey and LiveKit, and since 2026-12-29 with SurrealDB on its durable store too |
| Real encrypted media, wrong key and removed member | Met for video. Sound wasn't counted separately |
| Screenshots at the listed sizes, a film of the walk | Made; looked at by the author only |
| WCAG 2.2 AA | Tested by script: names, keyboard, focus, contrast of every word on a plain ground in both themes, target sizes, 200 % zoom. No test with a screen reader's user |
| 95 of 100 frames within 16.7 ms on a reference computer, 33.3 ms on a phone | 16.8 ms on this machine, one frame of its 60 Hz screen, and only when idle. No real phone was measured |
| Real phones, Safari on Apple systems | Open. WebKitGTK is the same engine with another system around it |
| 24-hour soak | Open. 30 minutes ran: 400 devices, 300 messages a second on Iggy, one connection dropped every second, 539,995 sent, none lost, doubled or out of order |
| Many machines, a rolling update, network partitions between data centres | Open |
| Deployment and live headers | Open: needs access to the domain ([runbook](../RUNBOOKS/website.md)) |
| Review of a published run by a second person | Open |
| Legal review of the public pages | Open |

## Seen in the 30-minute run

The delivery service grew from 52 to 464 MiB, evenly, by about 800 bytes a message. This report first
blamed the memory of repeated sends. A profile on 2026-12-28 named two holders, and the first is the
larger:

- **Copies of delivered messages.** The cache that serves readers kept each sealed record, about 640
  bytes, after it was delivered, up to 64 MiB a partition.
- **The memory of repeated sends**: about 90 bytes a message, for six hours.

Both are fixed. A delivered record leaves the cache. A send is kept whole for five minutes and then
as a 12-byte entry that points into Iggy, where the full key is compared, so a repeat is recognised
for the same six hours as before, also after a restart ([PROTOCOL](../PROTOCOL.md) §3.2).

The same load before and after, 400 devices and 256-byte messages, with none lost, doubled or out of
order in any run:

| Run | Before | After |
| --- | --- | --- |
| 30 minutes at 300 messages a second | 216 MiB | 99 MiB |
| 22 minutes with every time window divided by 20 and a target of 6,000 a second; past the 18 minutes where it should level off | 929 MiB, highest about 957 | 200 MiB |
| Messages sent in the second run | 6,026,360 | 6,802,708 |

In the second run the memory after the fix was 186 to 200 MiB from minute 14 to the end. Machine: Apple
M5 Pro, 18 cores, 48 GB; Iggy in a Podman machine with 8 processors and 20 GiB; delivery built for
release with 6 workers, 4 storage threads, 8 partitions and TLS; the load generator on the same
machine, with builds running beside it some of the time. It isn't the machine of the first
measurement, so 464 MiB compares with neither column. Six hours at full length haven't been run: that
is for the 24-hour soak.

## Privacy

- The website makes no request except for its own files. It has no cookies, no analytics, no forms
  and no third party. A test intercepts every request while text is typed.
- What a visitor types stays in the memory of the page. A shared link holds fixed fixtures and
  commands; a run with typed text can't be shared.
- The service's view in the simulator comes from its own projection. A test fails when a name, a
  text or a device's alias appears in it.
- A published run holds named fields only, and is refused when it holds anything else.
- The lab listens on this machine only, with a new key at every start.

## Dependencies

No Rust dependency is new to the workspace's lockfile. The website's build uses `vite` (bundling,
a development server) and `typescript` (types), both pinned, neither in what visitors get. The
tests use `playwright` and `selenium` from continuous integration's Python. There is no Three.js:
the scenes are SVG drawn by our own code, which needs no GPU, stays sharp at every size and lets a
screen reader and the tests see the same elements; one renderer serves every device.

## Look again

- Claims on the public pages and their sources: [`claims.json`](../../apps/site/claims.json), checked
  by every build.
- What is modelled and what isn't: [the simulator](../simulation/README.md).
- Pictures: `python3 apps/site/tests/pictures.py OUT`, and `OUT film` for the walk.
- Clips one by one: `npx vite` in `apps/site`, then `/gallery/`.
