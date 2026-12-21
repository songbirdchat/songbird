"""Disposable two-account integration test only. Never accepts a deployment URL."""
import base64
import json
import os
import re
import sys
from http.client import HTTPConnection
from pathlib import Path


def require(condition, step):
    if not condition:
        raise RuntimeError(f"Group restore lab refused at {step}")


source, target = sys.argv[1:]
address = os.environ["SONGBIRD_TEST_SURREALDB"]
require(os.environ.get("SONGBIRD_GROUP_RESET_LAB") == "synthetic-only", "opt-in")
require(re.fullmatch(r"127\.0\.0\.1:[0-9]{1,5}", address), "loopback")
require(re.fullmatch(r"it_[0-9a-f]{16}", source), "fixture source")
require(re.fullmatch(r"restore_[0-9a-f]{16}", target), "fresh destination")
auth = base64.b64encode(("root:" + os.environ["SONGBIRD_TEST_SURREALDB_PASS"]).encode())


def request(db, path, body=None):
    con = HTTPConnection(address, timeout=30)
    headers = {"Authorization": "Basic " + auth.decode(), "surreal-ns": "songbird",
               "surreal-db": db}
    if path == "sql":
        headers.update({"Accept": "application/json", "Content-Type": "text/plain"})
    try:
        con.request("GET" if body is None else "POST", "/" + path, body, headers)
        response = con.getresponse()
        require(response.status == 200, path)
        data = response.read(64 * 1024 * 1024 + 1)
        require(len(data) <= 64 * 1024 * 1024, "fixture size")
        return data
    finally:
        con.close()


def query(db, sql, step):
    rows = json.loads(request(db, "sql", sql.encode()))
    require(rows and all(r.get("status") == "OK" for r in rows), step)
    return rows[-1]["result"]


def counts(db):
    result = []
    tables = query(db, "INFO FOR DB;", "inspect fixture tables")["tables"]
    for table in ("account", "device", "pg1_head", "pg1_entry", "grp"):
        if table == "grp" and table not in tables:
            result.append(0)
            continue
        rows = query(db, f"SELECT count() FROM {table} GROUP ALL;", "count " + table)
        result.append(rows[0]["count"] if rows else 0)
    return result


before = counts(source)
require(before[:3] == [2, 2, 1] and before[3] >= 2 and before[4] == 0, "source shape")
snapshot = request(source, "export")
require(snapshot.startswith(b"-- ") and b"USE NS " not in snapshot, "export")
query(source, f"DEFINE DB {target};", "create destination")
request(target, "import", snapshot)
require(counts(target) == before, "restored counts")
# Only the disposable restore receives the obsolete row. The original is unchanged.
query(target, """
    DEFINE TABLE grp SCHEMALESS;
    DEFINE TABLE grp_link SCHEMALESS;
    DEFINE TABLE grp_req SCHEMALESS;
    DEFINE TABLE grp_prune SCHEMALESS;
    DEFINE TABLE grp_log SCHEMALESS;
    DEFINE TABLE grp_fanout SCHEMALESS;
    DEFINE TABLE gavatar SCHEMALESS;
    DEFINE TABLE cmty SCHEMALESS;
    DEFINE TABLE cmty_grp SCHEMALESS;
    CREATE grp:[<bytes>'synthetic-group!'] SET epoch=0, rev=0,
    state=<bytes>'tree', roster=<bytes>'test', last=<bytes>'', meta=<bytes>'',
    meta_v=0, devs=[] RETURN NONE;""", "old fixture")
require(counts(target)[4] == 1, "one obsolete group")
reset = Path(__file__).with_name("reset-beta.surql").read_text()
bindings = f"""LET $confirmation='reset-prelaunch-groups';
LET $expected_namespace='songbird'; LET $expected_database='{target}';
LET $expected_groups=1;"""
query(target, bindings + reset, "scoped reset")
require(counts(target) == before and counts(source) == before, "post-reset counts")
print("Restored synthetic database and verified reset counts.")
