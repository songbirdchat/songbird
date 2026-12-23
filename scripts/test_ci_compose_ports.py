"""The host bindings and the clients must select the same nine ports."""
import re
import socket
import unittest
from contextlib import ExitStack
from pathlib import Path

from ci_compose_ports import select_ports


class ComposePorts(unittest.TestCase):
    def test_skip_busy_tcp_and_udp(self):
        with ExitStack() as stack:
            def hold(kind):
                sock = stack.enter_context(socket.socket(socket.AF_INET, kind))
                sock.bind(("127.0.0.1", 0))
                return sock.getsockname()[1]

            tcp = hold(socket.SOCK_STREAM)
            baseline = select_ports(p for p in range(20000, 20100) if p != tcp)
            udp = baseline["SB_PORT_LIVEKIT_UDP"]
            busy = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
            busy.bind(("127.0.0.1", udp))
            ports = select_ports([tcp, *(p for p in range(20000, 20100) if p != tcp)])
            compose = Path(__file__).resolve().parents[1] / "deploy/compose/compose.yaml"
            self.assertEqual(set(ports), set(re.findall(r"SB_PORT_[A-Z_]+", compose.read_text())))
            self.assertEqual(len(set(ports.values())), len(ports))
            self.assertNotIn(tcp, ports.values())
            self.assertNotIn(udp, ports.values())

    def test_exhaustion(self):
        with self.assertRaises(RuntimeError):
            select_ports([])


if __name__ == "__main__":
    unittest.main()
