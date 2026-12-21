"""Offline regression tests for the TestFlight release check."""

import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest
import zipfile

CHECK = Path(__file__).with_name("check-testflight-kt.py")
MODULE = runpy.run_path(str(CHECK))
PINS = json.loads(MODULE["PINS"].read_bytes())


class PublicPins(unittest.TestCase):
    def test_play_bundle_must_have_both_keys_in_the_arm64_core(self):
        log, vrf = (PINS[k].encode() for k in ("log", "vrf"))
        with tempfile.TemporaryDirectory() as tmp:
            bundle = Path(tmp) / "app.aab"
            for content in [None, b"", log, vrf, log + b"\0" + vrf]:
                with zipfile.ZipFile(bundle, "w") as archive:
                    archive.writestr("base/assets/other", log + vrf)
                    if content is not None:
                        archive.writestr("base/lib/arm64-v8a/libsongbird_ffi.so", content)
                if content == log + b"\0" + vrf:
                    MODULE["check_bundle"](bundle, MODULE["PINS"].read_bytes())
                else:
                    with self.assertRaises(SystemExit):
                        MODULE["check_bundle"](bundle, MODULE["PINS"].read_bytes())

    def test_both_executables_must_contain_the_reviewed_manifest(self):
        check = MODULE["check_app"]
        pins = MODULE["PINS"].read_bytes()
        with tempfile.TemporaryDirectory() as tmp:
            app = Path(tmp)
            main = app / "Songbird"
            notify = app / "PlugIns/SongbirdNotify.appex/SongbirdNotify"
            notify.parent.mkdir(parents=True)
            for target, other in [(main, notify), (notify, main)]:
                target.write_bytes(b"old build")
                other.write_bytes(b"before" + pins + b"after")
                with self.assertRaises(SystemExit):
                    check(app, pins)
            notify.write_bytes(pins)
            check(app, pins)

    def test_only_the_reviewed_manifest_is_embedded(self):
        read = MODULE["read_pair"]
        read(json.dumps(PINS), manifest=True)
        read(json.dumps({k: PINS[k] for k in ("log", "vrf")}))
        for raw in [
            "{}",
            "[]",
            "{",
            json.dumps(dict(PINS, log=PINS["vrf"], vrf=PINS["log"])),
            json.dumps(dict(PINS, log="ff" * 32)),
            json.dumps(dict(PINS, server="example.org")),
            json.dumps(dict(PINS, extra="unreviewed")),
            '{"log":"duplicate",' + json.dumps(PINS)[1:],
        ]:
            with self.assertRaises(SystemExit):
                read(raw, manifest=True)

    def test_partial_or_conflicting_overrides_stop_the_build(self):
        log, vrf = PINS["log"], PINS["vrf"]
        for left, right, ok in [
            (None, None, True),
            (log, vrf, True),
            (None, vrf, False),
            (log, None, False),
            (vrf, log, False),
            ("", vrf, False),
        ]:
            env = os.environ.copy()
            for name, value in [("SONGBIRD_KT_LOG_KEY", left), ("SONGBIRD_KT_VRF_KEY", right)]:
                if value is None:
                    env.pop(name, None)
                else:
                    env[name] = value
            result = subprocess.run([sys.executable, CHECK], env=env, capture_output=True)
            self.assertEqual(result.returncode == 0, ok)


if __name__ == "__main__":
    unittest.main()
