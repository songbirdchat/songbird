# Testing Songbird

Start with `cargo test --locked -p songbird-proto` for wire compatibility.
Run `cargo test --locked -p songbird-e2e --test invariants` for the client and
delivery service on loopback. The numbered tests in [invariants.rs](e2e/tests/invariants.rs)
record the guarantees referenced by the services.

| Test | Guarantee |
| --- | --- |
| `inv1` | Store an envelope before acknowledging the send. |
| `inv2` | Deliver in sequence order without gaps or duplicates. |
| `inv3` | Delete acknowledged messages and expire undelivered messages within 30 days. |
| `inv4` | Allow one live connection per device across the cluster. |
| `inv5` | Isolate slow consumers from other sessions. |
| `inv6` | Keep identifiers, IP addresses, secrets, and content out of telemetry. |
| `inv7` | Bound and validate untrusted input before allocating. |
| `inv8` | Make degraded behavior observable and recoverable. |
| `inv9` | Enforce authorization on the server. |

## Integration suites

[End-to-end tests](e2e/tests/) cover identity, messaging, sessions, media,
calls, presence, backups, abuse controls, and background jobs. Use `--test`
to select a suite, for example `cargo test --locked -p songbird-e2e --test messaging`.

Some suites need live stores. Start a disposable environment with
`cargo xtask compose up` and apply the environment variables from the
[CI integration job](../.github/workflows/ci.yml). Set `SONGBIRD_REQUIRE_STACK=1`
for the stack suites and `SONGBIRD_REQUIRE_SURREALDB=1` for registry tests
to fail on missing configuration. Stop the environment with `cargo xtask compose down`.

## Additional checks

- [Simulated delivery](../docs/simulation/README.md): written scenarios, random workloads and an independent checker
- [Group interoperability](groups/) and [private group recovery](../bench/group-recovery/README.md)
- [Decoder fuzzing](../fuzz/README.md) and WebSocket conformance with `cargo xtask autobahn`
- [Load generation](../tools/loadgen/) and [benchmark harnesses](../bench/)
- [Mobile test matrix](../docs/qa/README.md) and [release verification](../docs/VERIFY.md)
