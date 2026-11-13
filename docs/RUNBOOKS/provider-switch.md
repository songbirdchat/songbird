# Recovery after a provider outage

Use this procedure when the primary environment is unavailable or a migration
is planned. Confirm the outage against provider status and host reachability.
The recovery environment uses the same OpenTofu and Ansible configuration with
the destination provider's variables in `deploy/tofu/providers/<cloud>.tfvars`.

Before rebuilding, verify access to the remote state and the latest usable
registry backup. Export the registry if the primary database is still reachable.
Changes after the last recoverable export may be lost. Finish with the
[registry restore procedure](backup-and-restore.md) before reopening traffic.

## Rebuild (one command, timed)

```bash
deploy/bin/env-up <env> scaleway [version]
```

It decrypts the environment secrets, creates network, firewalls and servers, generates the
inventory, waits for SSH, then runs `site.yml`: hardening, nftables, Docker, certificates,
SurrealDB, Valkey, RustFS, LiveKit and the Songbird services, ending with health checks. Timings
are appended to `deploy/drill-timings.tsv`.

Then: restore data (backup runbook), switch DNS to the new edge addresses, and set
`active_cloud` in the SOPS file so `deploy/bin/rollout` targets the new provider.

## Drill (gate for infrastructure, then quarterly)

1. `time deploy/bin/env-up staging hetzner`
2. `deploy/bin/env-down staging hetzner --yes-destroy-staging`
3. `time deploy/bin/env-up staging scaleway`
4. Record both timings, failures and fixes in the drill report; tear down when done.

- Verification: every `/readyz` 200; `cargo xtask smoke`-equivalent checks in `site.yml` pass;
  from delivery, the end-to-end delivery checker passes against the new environment.
