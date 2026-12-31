> **Development branch. Production delivery is disabled.** Only memory and SurrealDB
> are available for development. The [FoundationDB trial](trials/fdb-mailbox/README.md)
> needs client enrollment, offline reads, deletion and recovery validation before cutover.
> Keep existing deployments on their current release. No migration runs on startup.
> Earlier reports and recorded benchmarks describe the software at the time of each run.

<p align="center">

  <img src="design/icon/songbird-512.png" width="92" height="92" alt="">
</p>

<h1 align="center">Songbird</h1>

<p align="center">
  End-to-end encrypted messaging for iOS, Android, and desktop
</p>

<p align="center">
  <a href="docs/README.md">Documentation</a> ·
  <a href="docs/PROTOCOL.md">Protocol</a> ·
  <a href="docs/THREAT_MODEL.md">Threat model</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="SECURITY.md">Security</a>
</p>

Songbird supports direct messages, private groups, voice and video calls, file sharing,
and encrypted backups. SwiftUI, Jetpack Compose, and GPUI provide the interfaces.
The clients share a Rust implementation of sessions, encryption, local storage, and sync.

**Development status** · Songbird is in testing. Protocols and storage formats can change.
Use disposable accounts and data when running a development build. See the
[release checklist](docs/VERIFY.md) for verification requirements.

## How delivery works

A client encrypts a direct message for each recipient device. The delivery service
writes the envelopes to durable mailboxes before acknowledging the send. Each device
resumes from its own sequence number and acknowledges messages after local storage.
Unacknowledged envelopes expire after 30 days.

Private groups use a separate [encrypted group log](docs/PROTOCOL.md#6-private-groups-v1).
The [threat model](docs/THREAT_MODEL.md#1-what-the-server-may-see) describes the metadata
visible to each service, retention periods, and exceptions such as abuse reports.

## Getting started

Install Rust through [rustup](https://rustup.rs/), a C/C++ toolchain, CMake, and Perl.
Client builds also require the Protocol Buffers compiler (`protoc`) on the host.
Cargo selects the [pinned toolchain](rust-toolchain.toml). From a checkout, run the
wire protocol tests and the repository checks without starting external services.

```sh
cargo test --locked -p songbird-proto
cargo xtask workflows
cargo xtask server-fields
```

For integration tests, install Docker with Compose or Podman with a Compose provider.
The local stack includes SurrealDB, Valkey, RustFS, and LiveKit.

```sh
cargo xtask compose up
cargo xtask compose ps
cargo xtask smoke
cargo xtask compose down
```

To see delivery at work without a stack, build the website and its
[simulator](docs/simulation/README.md) with `cargo xtask sim site --open`.

See [development and testing](CONTRIBUTING.md#development) for test selection and
[desktop builds](apps/desktop/BUILDING.md) for platform dependencies.

## Repository layout

| Directory | Contents |
| --- | --- |
| [apps](apps/) | [iOS](apps/ios-native/), [Android](apps/android-native/), [desktop](apps/desktop/), the [website](apps/site/), and platform adapters |
| [crates](crates/) | Shared Rust libraries, including the [client core](crates/app-core/), [session runtime](crates/session/), and [wire codecs](crates/proto/) |
| [services](services/) | HTTP API, WebSocket delivery, push, background workers, calls, billing, and proxy |
| [design](design/) | Shared design tokens, icons, and sounds |
| [tests](tests/) · [fuzz](fuzz/) · [bench](bench/README.md) | Integration tests, decoder fuzzing, and benchmarks |
| [tools](tools/) · [xtask](xtask/) | Administration, load generation, code generation, and build automation |
| [deploy](deploy/) | Local infrastructure, provisioning, and [operations](docs/RUNBOOKS/README.md) |

## Security

Report vulnerabilities [privately](SECURITY.md). Keep message content, credentials, device
identifiers, and network addresses out of public issues and test output.

## License

Songbird is licensed under the [GNU Affero General Public License, version 3 only](LICENSE)
(`AGPL-3.0-only`). Third-party code and assets retain their respective licenses.

The license grants no trademark rights in the Songbird name or logo.
