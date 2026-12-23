"""Choose loopback ports for the two disposable Linux Compose jobs."""
import errno
import socket
from pathlib import Path

SERVICES = (
    "SURREALDB", "IGGY", "VALKEY_HOT", "VALKEY_JOBS", "RUSTFS",
    "WEBDAV", "LIVEKIT", "LIVEKIT_TCP", "LIVEKIT_UDP",
)


def select_ports(candidates):
    # A runner can use the development defaults (47xxx) for outbound traffic
    # while pulling images. Stay below its automatic port range throughout.
    ports = {}
    available = iter(candidates)
    for service in SERVICES:
        kind = socket.SOCK_DGRAM if service.endswith("_UDP") else socket.SOCK_STREAM
        for port in available:
            with socket.socket(socket.AF_INET, kind) as probe:
                try:
                    probe.bind(("127.0.0.1", port))
                except OSError as exc:
                    if exc.errno != errno.EADDRINUSE:
                        raise
                    continue
            ports["SB_PORT_" + service] = port
            break
        else:
            raise RuntimeError("Not enough available loopback ports for Compose")
    return ports


if __name__ == "__main__":
    lower = int(Path("/proc/sys/net/ipv4/ip_local_port_range").read_text().split()[0])
    for key, value in select_ports(range(20000, lower)).items():
        print(f"{key}={value}")
