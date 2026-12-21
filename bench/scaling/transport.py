"""Loopback checker for a delivery release binary and an optional baseline. Run from the workspace root."""

import argparse
import json
from pathlib import Path
import socket
import subprocess
import tempfile
import time


def certificates(root):
    # A disposable CA per invocation, never installed in any trust store.
    def openssl(*args):
        subprocess.run(["openssl", *args], cwd=root, check=True, stderr=subprocess.PIPE)

    common = ["-new", "-nodes", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1"]
    openssl("req", *common, "-x509", "-days", "1", "-subj", "/CN=loopback-test",
            "-addext", "basicConstraints=critical,CA:TRUE", "-keyout", "ca.key", "-out", "ca.pem")
    openssl("req", *common, "-subj", "/CN=localhost", "-keyout", "host.key", "-out", "host.csr")
    (root / "extensions").write_text("subjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\n")
    openssl("x509", "-req", "-days", "1", "-in", "host.csr", "-CA", "ca.pem",
            "-CAkey", "ca.key", "-set_serial", "1", "-extfile", "extensions", "-out", "host.pem")


def trial(args, root, engine, scenario, tls):
    with socket.socket() as a, socket.socket() as b:
        a.bind(("127.0.0.1", 0))
        b.bind(("127.0.0.1", 0))
        addr = f"127.0.0.1:{a.getsockname()[1]}"
        admin = f"127.0.0.1:{b.getsockname()[1]}"
    config = root / "server.toml"
    settings = f"""[common]
environment="dev"
admin_listen="{admin}"
shutdown_grace_secs=5
[common.log]
format="pretty"
filter="warn"
[delivery]
listen="{addr}"
server_name="localhost"
[delivery.directory]
file="{root}/devices.toml"
[delivery.runtime]
workers={args.workers}
storage_threads=1
"""
    if tls:
        settings += f"""[delivery.tls]
cert_chain="{root}/host.pem"
key={{file="{root}/host.key"}}
"""
    config.write_text(settings)
    result = root / "result.json"
    # Eight group sends per second per sender, below the session limit of ten.
    rate = args.rate or (512 if scenario == "group" else 2000)
    cmd = [args.loadgen, "run", "--addr", addr, "--seeds", root / "seeds.txt",
           "--scenario", scenario, "--rate", str(rate), "--secs", str(args.seconds),
           "--size", "256", "--threads", "4", "--group-size", "8", "--settle-secs", "10",
           "--json-out", result]
    if args.metrics:
        cmd.extend(["--admin", admin])
    if tls:
        cmd.extend(["--tls-ca", root / "ca.pem"])
    result.unlink(missing_ok=True)
    server = subprocess.Popen([getattr(args, engine), "--config", config])
    try:
        time.sleep(0.7)
        if server.poll() is not None:
            raise RuntimeError(f"{engine} exited before the run")
        subprocess.run(cmd, check=True, timeout=args.seconds + 40, stdout=subprocess.DEVNULL)
        record = json.loads(result.read_text())
        record.update(engine=engine, tls=tls, workload=scenario, workers=args.workers)
        print(json.dumps(record), flush=True)
    finally:
        if server.poll() is None:
            server.terminate()
        try:
            server.wait(timeout=10)
        except subprocess.TimeoutExpired:
            server.kill()
            server.wait()
            raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", default="target/release/songbird-delivery")
    parser.add_argument("--baseline", help="Compare against a second delivery build")
    parser.add_argument("--loadgen", default="target/release/songbird-loadgen")
    parser.add_argument("--rounds", default=4, type=int)
    parser.add_argument("--seconds", default=8, type=int)
    parser.add_argument("--plain", action="store_true")
    parser.add_argument("--metrics", action="store_true", help="Collect Linux server metrics")
    parser.add_argument("--devices", type=int, default=64)
    parser.add_argument("--workers", type=int, default=1)
    parser.add_argument("--rate", type=int, help="Offered sends/s for a single scenario")
    parser.add_argument("--scenario", choices=("steady", "group", "reconnect"))
    args = parser.parse_args()
    if args.rate is not None and (args.rate < 1 or args.scenario is None):
        parser.error("--rate needs a positive value and an explicit --scenario")
    if min(args.rounds, args.seconds, args.workers, args.devices) < 1:
        parser.error("rounds, seconds, workers and devices must be positive")
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        subprocess.run([args.loadgen, "keys", "--devices", str(args.devices), "--out", root],
                       check=True, stdout=subprocess.DEVNULL)
        if not args.plain:
            certificates(root)
        for scenario in ([args.scenario] if args.scenario else ("steady", "group", "reconnect")):
            for i in range(args.rounds):
                order = ("baseline", "candidate") if args.baseline else ("candidate",)
                for engine in order if i % 2 == 0 else reversed(order):
                    trial(args, root, engine, scenario, not args.plain)


if __name__ == "__main__":
    main()
