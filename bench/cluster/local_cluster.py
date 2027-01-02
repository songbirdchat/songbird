#!/usr/bin/env python3
"""Exercise real Songbird delivery processes on loopback. Requires local Podman.

    local_cluster.py [valkey|direct]

Three nodes routing over Valkey (default) or over node links serve steady traffic, then traffic
while each node is restarted in turn, then while each is killed in turn, then a reconnect storm.
Build songbird-admin, songbird-loadgen and songbird-delivery first. The pinned
images from deploy/compose/compose.yaml must already be in the local image store.
"""
from contextlib import ExitStack
from pathlib import Path
import json
import os
import re
import secrets
import signal
import socket
import subprocess as sp
import sys
import tempfile
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
BIN = Path(os.environ.get("SONGBIRD_BIN", ROOT / "target/debug")).resolve()
NODES = "abc"
DEVICES = 24
HOST = "127.0.0.1"
STREAM = "localm4"


def check(report, output, scenario):
    verdict = report["checker"]
    n = report["sends"]
    counts = [report["deliveries_expected"], verdict["expected"], verdict["delivered"]]
    if (report["devices"] != DEVICES or n <= 0 or any(value != n for value in counts) or report["rejected"]
            or not verdict["passed"] or any(verdict[key] for key in
            ("lost", "duplicates", "seq_violations", "fifo_violations"))
            or not re.search(r" failed_clients=0$", output, re.M)
            or not re.search(r" unexpected=0 stale_from_earlier_runs=0 ", output)):
        # Keep only numeric counters on failure. Raw fixture output is temporary.
        fields = ("failed_clients", "unexpected", "stale_from_earlier_runs")
        counters = {key: int(count) for key, count in re.findall(r"(\w+)=(\d+)", output)
                    if key in fields}
        print(scenario, "sent", n, "rejected", report["rejected"], verdict, counters)
        raise RuntimeError(f"{scenario} delivery check failed")
    if scenario == "storm":
        if report["storm_recovery_secs"] is None:
            raise RuntimeError("some clients failed to reconnect")
        print(f"storm recovery {report['storm_recovery_secs']:.2f} seconds")
    print(f"{scenario}: {n} accepted and delivered, {report['retries']} retries, "
          "zero lost, duplicate, sequence or FIFO errors", flush=True)


def ports():
    with ExitStack() as stack:
        sockets = [stack.enter_context(socket.socket()) for _ in range(2 + 4 * len(NODES))]
        for sock in sockets:
            sock.bind((HOST, 0))
        return [sock.getsockname()[1] for sock in sockets]


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=20)
        except sp.TimeoutExpired:
            process.kill()
            process.wait()
            raise


def pod(stack, image, port, env, *args):
    compose = (ROOT / "deploy/compose/compose.yaml").read_text()
    ref = re.search(rf"image: ({image}:[^@\s]+@sha256:[a-f0-9]{{64}})", compose)[1]
    name = "songbird-cluster-" + secrets.token_hex(8)
    cmd = ["podman", "run", "--pull=never", "--rm", "-d", "--name", name,
           "--security-opt=no-new-privileges", "-p", f"{HOST}:{port}:{port}"]
    stack.callback(sp.run, ["podman", "rm", "-f", "--ignore", name],
                   check=True, stdout=sp.DEVNULL, timeout=30)
    sp.run([*cmd, *["-e" + key for key in env], "docker.io/" + ref, *args],
           check=True, timeout=45, stdout=sp.DEVNULL, env={**os.environ, **env})
    return name


def run(w, stack, router):
    db, vk, *links = ports()
    node = {n: links[4*i:4*i+4] for i, n in enumerate(NODES)}

    def addr(port):
        return f"{HOST}:{port}"

    w = w.resolve()
    for key in ["idempotency", "cluster", "db", "valkey"]:
        (w / key).write_text(secrets.token_hex(32))
    pod(stack, "surrealdb/surrealdb", db, {
        "SURREAL_USER": "root", "SURREAL_PASS": (w / "db").read_text(),
    }, "start", "--bind", f"0.0.0.0:{db}", "surrealkv:///tmp/mailbox.db?sync=every")
    valkey = pod(stack, "valkey/valkey", vk, {
        "REDISCLI_AUTH": (w / "valkey").read_text()
    }, "sh", "-c", f'exec valkey-server --port {vk} --save "" --appendonly no --requirepass "$REDISCLI_AUTH"')

    def admin(*args):
        sp.run([BIN / "songbird-admin", "ca", *args], check=True, timeout=15, stdout=sp.DEVNULL)

    admin("init-root", "--out", w / "root", "--env", "dev")
    admin("init-intermediate", "--root", w / "root", "--out", w / "ca", "--env", "dev")
    sp.run([BIN / "songbird-loadgen", "keys", "--devices", str(DEVICES),
            "--out", w / "keys"], check=True, stdout=sp.DEVNULL, timeout=30)
    procs = {}
    for n, (listen, health, link, routes) in node.items():
        name = f"delivery.{n}.songbird.internal"
        admin("issue", "--ca", w / "ca", "--name", name, "--san", name, "--out", w / n)
        direct = f"""[delivery.router.direct]
listen = "{addr(routes)}"
advertise = "{addr(routes)}"
""" if router == "direct" else ""
        (w / n / "node.toml").write_text(f"""
[common]
environment = "dev"
admin_listen = "{addr(health)}"
shutdown_grace_secs = 5
[common.log]
format = "pretty"
filter = "warn"
[delivery]
listen = "{addr(listen)}"
server_name = "localhost"
[delivery.directory]
file = "{w}/keys/devices.toml"
[delivery.runtime]
workers = 1
storage_threads = 2
[delivery.mailbox]
backend = "surrealdb"
[delivery.mailbox.surrealdb]
addr = "{addr(db)}"
host = "localhost"
user = "root"
pass = {{ file = "{w}/db" }}
database = "{STREAM}"
idempotency_secret = {{ file = "{w}/idempotency" }}
[delivery.router]
backend = "{router}"
[delivery.router.valkey]
addr = "{addr(vk)}"
pass = {{ file = "{w}/valkey" }}
cluster_secret = {{ file = "{w}/cluster" }}
{direct}[delivery.cluster]
node_name = "{name}"
link_listen = "{addr(link)}"
link_advertise = "{addr(link)}"
cert_chain = "{w}/{n}/{name}.crt"
key = {{ file = "{w}/{n}/{name}.key" }}
ca = "{w}/{n}/ca.crt"
""")
    for port in [db, vk]:
        for _ in range(100):
            try:
                with socket.create_connection((HOST, port), timeout=1):
                    break
            except OSError:
                time.sleep(.1)
        else:
            raise RuntimeError(("SurrealDB" if port == db else "Valkey") + " failed to start")
    http = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def start(n):
        log = stack.enter_context((w / n / "output").open("ab"))
        p = sp.Popen([BIN / "songbird-delivery", "--config", w / n / "node.toml"],
                     stdout=log, stderr=sp.STDOUT)
        stack.callback(stop, p)
        procs[n] = p
        for _ in range(200):
            if p.poll() is not None:
                raise RuntimeError(f"node {n} exited with status {p.returncode}")
            try:
                with http.open("http://" + addr(node[n][1]) + "/readyz", timeout=1) as r:
                    if r.status == 200:
                        return
            except OSError:
                pass
            time.sleep(.1)
        raise RuntimeError(f"node {n} never ready")

    def restart(n):
        stop(procs[n])
        if procs[n].returncode:
            raise RuntimeError("delivery shutdown failed")
        start(n)
        return "restarted"

    def kill(n):
        procs[n].kill()
        procs[n].wait()
        start(n)
        return "killed and started"

    def load(scenario, seconds, disturb=None, previous=None):
        name = disturb.__name__ if disturb else scenario
        path = w / f"{name}.json"
        args = [BIN / "songbird-loadgen", "run", "--addr", ",".join(addr(p[0]) for p in node.values()),
                "--seeds", w / "keys/seeds.txt", "--scenario", scenario, "--secs", str(seconds),
                "--rate", "24", "--threads", "2", "--settle-secs", "30", "--json-out", path,
                "--save-resume", path.with_suffix(".resume")]
        if previous:
            args.extend(["--resume-from", w / f"{previous}.resume"])
        with sp.Popen(args, stdout=sp.PIPE, stderr=sp.STDOUT, text=True) as loadgen:
            try:
                if disturb:
                    time.sleep(3)
                    for n in NODES:
                        done = disturb(n)
                        if loadgen.poll() is not None:
                            raise RuntimeError("traffic ended before the nodes were back")
                        print(done, n, flush=True)
                        time.sleep(1)
                output, _ = loadgen.communicate(timeout=seconds+60)
            finally:
                stop(loadgen)
        if not path.exists():
            raise RuntimeError("load generator failed before checker")
        check(json.loads(path.read_text()), output, name)
        if loadgen.returncode:
            raise RuntimeError("load generator failed")

    for n in NODES:
        start(n)
    load("steady", 3)
    load("steady", 24, disturb=restart, previous="steady")
    load("steady", 40, disturb=kill, previous="restart")
    load("storm", 6, previous="kill")


if __name__ == "__main__":
    chosen = sys.argv[1] if len(sys.argv) > 1 else "valkey"
    if chosen not in ("valkey", "direct"):
        sys.exit(__doc__)
    os.umask(0o077)
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    with tempfile.TemporaryDirectory(prefix="songbird-cluster-") as tmp, ExitStack() as stack:
        run(Path(tmp), stack, chosen)
