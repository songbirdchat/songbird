# Contributing to Songbird

Start from `main` and keep each pull request focused on one change. For a bug, include
the smallest reproduction and a regression test. For a protocol change, describe how
existing clients read new data and how new clients read stored data.

Use [private reporting](SECURITY.md) for vulnerabilities. Public issues should contain
synthetic examples only.

## Licensing

Submit original contributions under [AGPL-3.0-only](LICENSE). If your change includes
third-party code or assets, identify the source and license in the pull request and
preserve the required notices.

## Branches and pull requests

Use the same change type for the branch and pull request. The title becomes the
squash commit subject.

| Branch | Pull request title |
| --- | --- |
| `fix/delivery-retry` | `fix(delivery): retry after a stale directory read` |
| `feat/chat-drafts` | `feat(desktop): restore drafts when reopening a chat` |
| `docs/backup-format` | `docs: describe backup manifest verification` |

- Types are `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `build`, `ci`, `chore`,
  `style`, and `revert`.
- Use `type/short-description` with lowercase ASCII letters, digits, and single hyphens.
  Branch names may contain up to 80 characters.
- Use `type(scope): subject` or `type: subject`. A scope uses the same spelling as a
  branch description. Add `!` before the colon for a breaking change.
- Write an imperative subject of at least eight characters. Keep the whole title
  within 72 characters and omit the final period.
- Use the same title format for commits. Explain the reason, compatibility constraints,
  and any operational consequences in the body.

Check the names locally with the same validator used by GitHub.

```sh
python3 scripts/check-names.py "$(git branch --show-current)" 'fix(delivery): retry after a stale directory read'
```

## Merge requirements

Keep the branch up to date with `main`. Every pull request, including a
documentation change, must pass the naming check, all jobs in
[CI](.github/workflows/ci.yml), both [CodeQL analyses](.github/workflows/codeql.yml)
and [container image checks](.github/workflows/images.yml). The image workflow
builds all seven services when the Docker definitions, `.dockerignore` or the
image workflow changes. Otherwise it reports that no builds are needed.

Required check names are tied to GitHub Actions in branch protection. Coordinate
any job renames with the repository maintainers so the required status is still
reported.

## Development

The root Cargo workspace covers the services, shared crates, tools, and integration tests.
Some clients and benchmarks have their own manifests and lockfiles. Run Cargo from
the workspace that owns the change. Keep lockfiles in version control.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked -p songbird-proto
cargo test --locked -p songbird-e2e --test invariants
```

Use `cargo xtask help` to inspect the automation. The fast CI suite runs
`cargo xtask ci fast` with nextest, cargo-deny, cargo-audit, and cargo-vet installed.
See [CI](.github/workflows/ci.yml) for tool versions and the environment variables
required by each live suite. Tests that need a live stack may skip when those variables
are absent. Report the suites that actually ran.

For native work, use [the build guide](docs/README.md#native-clients).
Keep generated bindings out of source control. For shared design updates, follow
[the token generation instructions](design/README.md) and commit the regenerated assets.

## Review criteria

- Preserve the [delivery invariants](tests/README.md). Cover failure, retry, and
  restart behavior when changing a storage or network boundary.
- Bound untrusted lengths before allocating. Add malformed input tests and update
  the [fuzz targets](fuzz/README.md) and test vectors when a decoder changes.
- Update the [protocol](docs/PROTOCOL.md) alongside wire changes. For changes to
  server-visible data, obtain maintainer approval, update the [threat model](docs/THREAT_MODEL.md)
  and [field inventory](docs/server-fields.toml), then run `cargo xtask server-fields`.
- Explain new dependencies and unsafe code. Document safety invariants at each
  unsafe boundary. Keep telemetry free of identifiers, content, addresses, and keys.
- Include the hardware, workload, configuration, throughput, and latency percentiles
  behind performance claims. Explain how operators can detect and recover from new
  failure modes in the [runbooks](docs/RUNBOOKS/README.md).
