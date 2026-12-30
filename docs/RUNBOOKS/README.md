# Operations runbooks

Start with the symptom and record the affected environment, release and UTC
time range. Check readiness and aggregate metrics before restarting a service.
Preserve diagnostic evidence without copying message content, tokens or device
identifiers. The evidence column distinguishes local tests from deployment drills.

## Index

| Symptom or task | Runbook | Evidence |
| --- | --- | --- |
| Isolated private group recovery | [Private groups](private-groups.md) | 2026-12-20, synthetic clients and local database |
| Failed deployment, rollback | [Deploy and rollback](deploy-and-rollback.md) | Pending first deployment |
| Internal certificate expiry or compromise | [mTLS rotation](mtls-rotation.md) | Leaf issuance and renewal tests |
| Secret exposure, rotation, people changes | [Secrets rotation](secrets-rotation.md) | No drill recorded |
| Provider loss, rebuild at the second provider | [Provider switch](provider-switch.md) | No drill recorded |
| Delivery: overload, slow consumers, store unavailable, auth failures, deploy drain | [Delivery](delivery.md) | load-generator runs and e2e tests |
| Jobs, push, attachments, account deletion, registry busy | [Background jobs and push](jobs-push-api-worker.md) | live tests and background job tests only |
| Media: GIF provider outage, uploads failing, storage growth, download abuse | [Media](media.md) | live tests only (`media_live`, `media`) |
| Missing map tiles or unavailable place search | [Maps](maps.md) | No drill recorded |
| Calls: a LiveKit node or its Valkey down, TURN over TLS failing, webhooks failing, rotating the LiveKit secret | [Calls](calls.md) | live tests (`calls`), the E2EE harness (`tools/calls-harness`) |
| Registry loss or corruption, mailbox loss, backups or verification failing, compromise | [Backup and restore](backup-and-restore.md) | 2026-11-13: restore under load on compose ([Drills](drills.md)); off-site restore unverified |
| Billing: provider outages, notifications failing, refunds, the token secret | [Billing](billing.md) | live tests only (`billing_live`) |
| Publishing or rolling back the website | [Website](website.md) | Built and tested on one machine; never deployed |
| Working with simulated campaigns | [Simulator lab](sim-lab.md) | Local use and tests (`tools/sim-lab`) |
| Abuse: floods, spam, standings, moderation, appeals | [Abuse](abuse.md) | live tests only (`abuse_controls`) |
| Legal requests, transparency reports, support tickets | [Legal requests](legal-requests.md) | live tests only (`support_live`, `plans_live`); the process awaits counsel |
| Android builds to testers (Play internal testing, App Distribution), the release and upload keys, pushes not arriving | [Android testers](android-testers.md) | first build 2026-12-12 |

## Verify recovery

1. Reproduce the operation with a synthetic account and compare the client result
   with service counters.
2. Confirm queue depth and error rates return to normal. Check delivery for loss,
   duplicates and ordering.
3. Record recovery time, affected versions, corrective action and residual impact.
   Include the workload and any skipped recovery paths in the [drill log](drills.md).
