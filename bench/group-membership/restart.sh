#!/bin/sh
# Use only a new disposable container, no mounts, no live data.
set -eu
SONGBIRD_TEST_SURREALDB_PASS=$(openssl rand -hex 20)
SONGBIRD_GROUP_RESTART_RUN=$(openssl rand -hex 16)
export SONGBIRD_TEST_SURREALDB_PASS SONGBIRD_GROUP_RESTART_RUN SONGBIRD_REQUIRE_SURREALDB=1
unset SONGBIRD_TEST_SURREALDB_USER
db=$(docker run --rm -d -p 127.0.0.1::8000 surrealdb/surrealdb:v4 start --user root \
    --pass "$SONGBIRD_TEST_SURREALDB_PASS" --bind 0.0.0.0:8000 surrealkv:/tmp/group-restart)
trap 'docker stop "$db" >/dev/null 2>&1 || true' EXIT
trial() {
    SONGBIRD_TEST_SURREALDB=$(docker port "$db" 8000/tcp | head -1)
    export SONGBIRD_TEST_SURREALDB SONGBIRD_GROUP_RESTART_PHASE="$1"
    case "$SONGBIRD_TEST_SURREALDB" in 127.0.0.1:*) ;; *) exit 1 ;; esac
    n=0
    until curl --silent --fail --max-time 1 "http://$SONGBIRD_TEST_SURREALDB/health" >/dev/null; do
        n=$((n+1))
        if [ "$n" -gt 40 ]; then echo "Local database did not start" >&2; exit 1; fi
        sleep 0.3
    done
    cargo test --locked --offline -p songbird-accounts --test registry_live \
        --features private-groups private_log_process_restart -- --ignored
}
trial write
docker restart --time 0 "$db" >/dev/null
trial read
