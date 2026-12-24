# Security policy

## Reporting a vulnerability

[Open a private security advisory](https://github.com/songbirdchat/songbird/security/advisories/new)
for vulnerabilities in Songbird. Keep security findings out of public issues, discussions,
and pull requests until a fix is available.

Include the affected component, commit or build, platform, prerequisites, and steps to
reproduce with synthetic accounts. Describe the observed impact and what you expected.
If a regression test or minimal proof of concept is available, attach it privately.

Remove credentials, recovery material, message content, private keys, live identifiers,
IP addresses, and personal data from all logs and screenshots. If a credential was
exposed, revoke or rotate it before sharing the report.

## Scope

Songbird is under active development. Reports against `main` and current test builds
are welcome across the native clients, Rust libraries, services, build automation,
and deployment configuration. Include the revision for older builds so maintainers
can check whether the issue persists.

Use local, isolated deployments and accounts you control. Do not access other
people’s data, interrupt shared services, or test third-party infrastructure.

## Handling reports

Maintainers review reports privately, assess affected versions, and coordinate fixes
and disclosure with the reporter. Fixes should include regression coverage and any
necessary migration or key rotation instructions. Let us know whether you would like credit.

The [threat model](docs/THREAT_MODEL.md) documents trust boundaries, retention,
and open risks. The [protocol reference](docs/PROTOCOL.md) describes the wire formats
and compatibility guarantees.
