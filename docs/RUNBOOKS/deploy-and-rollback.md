# Failed deployment and rollback

If the staged rollout fails, pause further batches. Inspect the failed host and
the version reported by Ansible. Check service readiness before assuming the
automatic rollback succeeded.

## Recover a failed batch

1. Check the installed version with
   `ssh -J root@<bastion> root@<host> cat /etc/songbird/version`. Verify that
   `/readyz` returns HTTP 200. Allow one health-check window of up to 60 seconds
   per host for the automatic rollback.
2. If the previous version is missing or unhealthy, verify compatibility with
   the current schema and run `deploy/bin/rollout <env> <good-version>`.
3. Check every host's version and readiness. Verify that
   `songbird_telemetry_refused_callsites_total` is zero and run the end-to-end
   delivery checker.
4. Record the failing revision and affected hosts. Add a regression test and
   release the correction under a new version.

## Normal deployment

1. Tag a release (`vX.Y.Z`, signed tag). `release.yml` builds twice, compares, signs, attests and
   publishes images.
2. Run the `deploy` workflow: environment `staging`, version `X.Y.Z`. Reviewers approve.
   It verifies signatures (`deploy/bin/verify-release`), then rolls out: canary, 25 %, rest.
3. Watch staging for the soak period, then the same for `production`.

Manual equivalent from the owner's machine: `deploy/bin/verify-release X.Y.Z && deploy/bin/rollout <env> X.Y.Z`.
