"""Install the private Europe index on the tester host. Run through deploy.sh."""
import bz2
import fcntl
import hashlib
from http.client import HTTPConnection
from ipaddress import IPv4Address
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile
import time
from urllib.request import urlopen

ROOT = Path("/opt/songbird")
URL = "https://download1.graphhopper.com/public/europe/photon-db-europe-1.0-latest.tar.bz2"
RESERVE = 35_000_000_000
BLOCK = 1024 * 1024


class Download:
    """Hash the compressed bytes as BZ2File consumes a non-seekable response."""

    def __init__(self, source):
        self.source = source
        # The publisher supplies MD5 to detect transfer errors. HTTPS authenticates the host.
        self.digest = hashlib.md5(usedforsecurity=False)

    def read(self, size):
        chunk = self.source.read(size)
        self.digest.update(chunk)
        return chunk


def extract(source, checksum, stage):
    if not re.fullmatch(r"[a-fA-F0-9]{32}", checksum):
        raise ValueError("invalid Photon checksum")
    download = Download(source)
    # GraphHopper concatenates bzip2 streams. tarfile's r|bz2 stops at the
    # first boundary. BZ2File follows them, even inside a single tar member.
    with bz2.BZ2File(download) as stream:
        with tarfile.open(fileobj=stream, mode="r|", bufsize=BLOCK) as archive:
            archive.copybufsize = BLOCK
            for entry in archive:
                parts = Path(entry.name).parts
                if (not (entry.isfile() or entry.isdir())
                        or parts[:1] != ("photon_data",) or ".." in parts):
                    raise ValueError("unexpected Photon archive member")
                if entry.size < 0 or shutil.disk_usage(stage).free < RESERVE + entry.size:
                    raise ValueError("insufficient space to install Photon safely")
                archive.extract(entry, stage, filter="data")
        # A tar reader can stop before trailing blocks or a later bzip2 stream.
        while stream.read(BLOCK):
            pass
    if download.digest.hexdigest() != checksum.lower():
        raise ValueError("Photon checksum mismatch")
    node = stage / "photon_data/node_1"
    if not node.is_dir() or not any(node.iterdir()):
        raise ValueError("missing Photon node data")


def compose(*args):
    deploy = ROOT / "deploy"
    subprocess.run(["docker", "compose", "-f", deploy / "compose.yaml",
                    "--project-directory", deploy, "--profile", "places",
                    *args, "photon"], check=True)


def start():
    # A running container must pick up the replacement bind mount.
    compose("up", "-d", "--no-deps", "--force-recreate", "--wait", "--wait-timeout", "660")


def verify():
    address = subprocess.check_output([
        "docker", "inspect", "-f",
        '{{(index .NetworkSettings.Networks "songbird_songbird").IPAddress}}',
        "songbird-photon"], text=True).strip()
    ip = IPv4Address(address)
    if not ip.is_private:
        raise ValueError("Photon must use the private compose network")
    for attempt in range(5):
        # A local health check must never follow a redirect or use an HTTP proxy.
        conn = HTTPConnection(str(ip), 2322, timeout=10)
        try:
            conn.request("GET", "/api?q=Bucharest&lang=en")
            with conn.getresponse() as r:
                if r.status != 200:
                    raise ValueError("Photon did not accept the health query")
                features = json.loads(r.read(BLOCK))["features"]
            for feature in features:
                lon, lat = feature["geometry"]["coordinates"]
                if 25.9 < lon < 26.3 and 44.3 < lat < 44.6:
                    return
        except (OSError, KeyError, ValueError):
            pass
        finally:
            conn.close()
        if attempt != 4:
            time.sleep(5)
    raise RuntimeError("Photon did not return Bucharest")


def activate(root, stage):
    live = root / "photon"
    previous = root / "photon.previous"
    if live.is_symlink() or previous.is_symlink() or previous.exists():
        raise RuntimeError("check the active index and archive photon.previous before updating")
    had_index = live.exists()
    if had_index:
        compose("stop")
        try:
            live.rename(previous)
        except OSError:
            start()
            raise
    try:
        stage.rename(live)
        start()
        verify()
    except BaseException:
        if live.exists():
            compose("stop")
            live.rename(stage)
        if had_index:
            previous.rename(live)
            start()
        raise


def main():
    if not hasattr(tarfile, "data_filter"):
        raise RuntimeError("Python tar extraction filters are required")
    os.umask(0o077)
    with (ROOT / "photon-import.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if (ROOT / "photon.previous").exists():
            raise RuntimeError("archive photon.previous before updating")
        with urlopen(URL + ".md5", timeout=30) as r:
            checksum = r.read(4096).decode("ascii").split()[0]
        with tempfile.TemporaryDirectory(dir=ROOT, prefix="photon-stage-") as work:
            stage = Path(work) / "index"
            stage.mkdir()
            with urlopen(URL, timeout=120) as r:
                extract(r, checksum, stage)
            subprocess.run(["chown", "-R", "65532:65532", stage], check=True)
            activate(ROOT, stage)
            print("Photon index verified and ready")


if __name__ == "__main__":
    main()
