"""Offline checks for the tester's private index installer."""
import bz2
import hashlib
import io
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import install


def fixture(name="photon_data/node_1/test", link=False):
    data = io.BytesIO()
    with tarfile.open(fileobj=data, mode="w") as archive:
        item = tarfile.TarInfo(name)
        if link:
            item.type = tarfile.SYMTYPE
            item.linkname = "/tmp"
        else:
            item.size = 10
        archive.addfile(item, io.BytesIO(b"0123456789"))
    raw = data.getvalue()
    # Split inside the first file, with an additional stream for trailing padding.
    packed = b"".join(bz2.compress(piece) for piece in (raw[:516], raw[516:2048], raw[2048:]))
    return io.BytesIO(packed), hashlib.md5(packed, usedforsecurity=False).hexdigest()


class Install(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.stage = self.root / "stage"
        self.stage.mkdir()
        self.live = self.root / "photon"
        self.live.mkdir()
        (self.live / "old").touch()
        self.previous = self.root / "photon.previous"
        self.enterContext(patch.object(install, "RESERVE", 0))

    def test_multiple_streams(self):
        install.extract(*fixture(), self.stage)
        self.assertEqual((self.stage / "photon_data/node_1/test").read_bytes(), b"0123456789")

    def test_checksum(self):
        archive, _ = fixture()
        with self.assertRaisesRegex(ValueError, "checksum"):
            install.extract(archive, "f" * 32, self.stage)
        self.assertTrue((self.live / "old").exists())

    def test_truncated_last_stream(self):
        archive, digest = fixture()
        with self.assertRaises((ValueError, EOFError)):
            install.extract(io.BytesIO(archive.getvalue()[:-4]), digest, self.stage)

    def test_other_roots_parent_paths_and_links(self):
        for args in [("elsewhere",), ("photon_data/../other",), ("photon_data/x", True)]:
            with self.subTest(args=args), self.assertRaises(ValueError):
                install.extract(*fixture(*args), self.stage)
        self.assertEqual(list(self.stage.iterdir()), [])

    def test_disk_reserve(self):
        with patch.object(install, "RESERVE", 1 << 60), self.assertRaisesRegex(ValueError, "space"):
            install.extract(*fixture(), self.stage)

    def test_reject_incomplete_index(self):
        with self.assertRaisesRegex(ValueError, "node data"):
            install.extract(*fixture("photon_data/wrong"), self.stage)

    def test_probe_requires_expected_geography_and_status(self):
        with patch.object(install.subprocess, "check_output", return_value="172.30.0.50"), \
                patch.object(install, "HTTPConnection") as conn, patch.object(install.time, "sleep"):
            response = conn.return_value.getresponse.return_value.__enter__.return_value
            response.status = 200
            response.read.return_value = b'{"features":[{"geometry":{"coordinates":[26.1,44.43]}}]}'
            install.verify()
            conn.return_value.close.assert_called_once()
            response.status = 503
            with self.assertRaises(RuntimeError):
                install.verify()
            response.status = 200
            response.read.return_value = b'{"features":[{"geometry":{"coordinates":[0,0]}}]}'
            with self.assertRaises(RuntimeError):
                install.verify()

    def test_probe_rejects_non_private_address(self):
        with patch.object(install.subprocess, "check_output", return_value="1.1.1.1"), \
                patch.object(install, "HTTPConnection") as conn, self.assertRaises(ValueError):
            install.verify()
        conn.assert_not_called()

    def test_swap_and_retain_previous(self):
        with patch.object(install, "compose"), patch.object(install, "verify") as verify:
            install.activate(self.root, self.stage)
            verify.assert_called_once()
            self.assertTrue((self.previous / "old").exists())
            with self.assertRaises(RuntimeError):
                install.activate(self.root, self.stage)

    def test_unhealthy_replacement_restores_old_index(self):
        with patch.object(install, "compose"), patch.object(install, "start") as start, \
                patch.object(install, "verify", side_effect=RuntimeError("not ready")):
            with self.assertRaisesRegex(RuntimeError, "not ready"):
                install.activate(self.root, self.stage)
            self.assertEqual(start.call_count, 2)
            self.assertTrue((self.live / "old").exists())
            self.assertFalse(self.previous.exists())

    def test_failed_first_install_leaves_no_active_index(self):
        self.live.rename(self.root / "unrelated")
        with patch.object(install, "compose"), patch.object(install, "start", side_effect=OSError):
            with self.assertRaises(OSError):
                install.activate(self.root, self.stage)
        self.assertFalse(self.live.exists())


if __name__ == "__main__":
    unittest.main()
