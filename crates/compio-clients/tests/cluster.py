"""Three disposable primaries. Use local Valkey or --redis with a cached Redis image."""
import argparse
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import time


def ports():
    while True:
        base = secrets.randbelow(12000) + 22000
        nodes = range(base, base + 3)
        sockets = []
        try:
            for p in nodes:
                for port in (p, p + 10000):
                    sock = socket.socket()
                    sockets.append(sock)
                    sock.bind(("127.0.0.1", port))
            return nodes
        except OSError:
            continue
        finally:
            for sock in sockets:
                sock.close()


def run(root, servers, nodes, container):
    password = secrets.token_hex(24)
    env = dict(os.environ, VALKEYCLI_AUTH=password, REDISCLI_AUTH=password)
    cli = (["docker", "exec", "-e", "REDISCLI_AUTH", container, "redis-cli"]
           if container else ["valkey-cli"])
    addresses = [f"127.0.0.1:{port}" for port in nodes]
    for port in nodes:
        wd = root / str(port)
        wd.mkdir()
        config = f"""bind {'0.0.0.0' if container else '127.0.0.1'}
port {port}
requirepass {password}
masterauth {password}
cluster-enabled yes
cluster-config-file nodes-{port}.conf
cluster-announce-ip 127.0.0.1
cluster-node-timeout 2000
save ""
appendonly no
"""
        if container:
            subprocess.run(["docker", "exec", "-i", container, "redis-server", "-",
                            "--daemonize", "yes"], input=config.encode(), check=True,
                           timeout=10, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        else:
            (wd / "local.conf").write_text(config)
            servers.append(subprocess.Popen(["valkey-server", "local.conf"], cwd=wd,
                                            stdout=subprocess.DEVNULL))

    def ready(check):
        for _ in range(150):
            if any(p.poll() is not None for p in servers):
                raise RuntimeError("local server stopped")
            if all(check in subprocess.run([*cli, "-h", "127.0.0.1", "-p", str(p),
                                            *check_cmd], env=env, capture_output=True,
                                           timeout=3).stdout for p in nodes):
                return
            time.sleep(.1)
        raise TimeoutError("cluster not ready")

    check_cmd = ["PING"]
    ready(b"PONG")
    subprocess.run([*cli, "--cluster", "create", *addresses, "--cluster-yes"],
                   env=env, check=True, timeout=40, stdout=subprocess.DEVNULL)
    check_cmd = ["CLUSTER", "INFO"]
    ready(b"cluster_state:ok")
    subprocess.run(["cargo", "test", "--locked", "--offline", "-p", "songbird-compio-clients",
                    "--test", "cluster_live", "--", "--ignored"],
                   env=dict(os.environ, SB_TEST_NODES=",".join(addresses), SB_TEST_PASS=password),
                   cwd=Path(__file__).resolve().parents[1], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--redis", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        processes = []
        container = None
        nodes = ports()
        try:
            if args.redis:
                publish = [v for p in nodes for v in ("-p", f"127.0.0.1:{p}:{p}")]
                container = subprocess.check_output(
                    ["docker", "run", "--pull=never", "--rm", "-d", *publish,
                     "docker.io/library/redis:8.10.2", "sleep", "180"], text=True
                ).strip()
            run(Path(work), processes, nodes, container)
        finally:
            if container:
                subprocess.run(["docker", "stop", "-t", "1", container], check=True,
                               stdout=subprocess.DEVNULL)
            for proc in processes:
                proc.terminate()
            for proc in processes:
                try:
                    proc.wait(5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
