# Release verification

Record the build revision, target platforms and deployment environment. Use
synthetic accounts and keep credentials out of evidence. For each check, record
the observed result, a link to the evidence and any remaining limitation.
Distinguish a skipped suite from a passing suite.

Before rollout, identify the previous working build and the last compatible
schema. After rollout, verify readiness and send a test message through a
reconnect. Follow the [rollback procedure](RUNBOOKS/deploy-and-rollback.md)
if a deployment fails its health check.

## Build and compatibility

- [ ] Run the [workspace checks](../CONTRIBUTING.md#development) and live integration suites.
- [ ] Check the [protocol vectors](PROTOCOL.md#13-test-vectors) on supported architectures.
- [ ] Exercise upgrades, interrupted migrations, and rollback with representative encrypted stores.
- [ ] Verify pinned dependencies, advisories, licenses, release signatures, and SBOMs.
- [ ] Check that release builds exclude development endpoints, test trust anchors, and drivers.

## Client behavior

- [ ] Run the [mobile test matrix](qa/README.md) on physical devices in both directions.
- [ ] Cover registration, linking, key changes, revocation, and recovery from an encrypted backup.
- [ ] Send a message offline, change the recipient device list, then reconnect and check for loss or duplication.
- [ ] Verify private group membership changes, pending removals, stale invites, and recovery.
- [ ] Check push notifications, calls from the lock screen, screen sharing, audio routing, and permissions.
- [ ] Verify screen reader navigation, keyboard focus, large text, reduced motion, and contrast.
- [ ] Test desktop distributions on each supported operating system.

## Operations and privacy

- [ ] Review [open risks](THREAT_MODEL.md#6-open-risks) and server field changes with the release owner.
- [ ] Check logs, crash reports, and metrics for personal data. Verify account export and deletion.
- [ ] Verify deployment credentials, provider registrations, DNS, certificates, and public key pins.
- [ ] Run sustained delivery and call load on the target host class. Record resource usage and recovery time.
- [ ] Rehearse [rollback](RUNBOOKS/deploy-and-rollback.md), [restore](RUNBOOKS/backup-and-restore.md),
      and [key rotation](RUNBOOKS/secrets-rotation.md). Verify delivery after recovery.
- [ ] Confirm payment sandbox results, moderation procedures, and legal review before enabling those services.
