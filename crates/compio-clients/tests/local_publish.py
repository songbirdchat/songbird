"""Run the release comparison twice against an isolated native Valkey process."""
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import time


def run(root):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    password = secrets.token_hex(24)
    (root / "bench.conf").write_text(f"""bind 127.0.0.1
port {port}
requirepass {password}
save ""
appendonly no
""")
    env = dict(os.environ, SB_REDIS_ADDR=f"127.0.0.1:{port}", SB_REDIS_PASS=password,
               SB_SAMPLES="5000")
    env.pop("SONGBIRD_TEST_IGGY", None)
    benchmark = Path(__file__).resolve().parents[3] / "target/release/examples/compare"
    with subprocess.Popen(["valkey-server", "bench.conf"], cwd=root,
                          stdout=subprocess.DEVNULL) as server:
        try:
            for _ in range(100):
                if server.poll() is not None:
                    raise RuntimeError("local server stopped")
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=1):
                        break
                except OSError:
                    time.sleep(.05)
            else:
                raise TimeoutError("local server not ready")
            for _ in range(2):
                subprocess.run([benchmark], check=True, env=env, timeout=120)
        finally:
            server.terminate()
            try:
                server.wait(5)
            except subprocess.TimeoutExpired:
                server.kill()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        run(Path(work))
