"""Regression checks for the QA evidence and open scenario exports."""
import csv
from pathlib import Path
import subprocess
import sys
import unittest


def run(*args, check=True):
    script = Path(__file__).with_name("qa-matrix.py")
    return subprocess.run([sys.executable, str(script), *args], capture_output=True,
                          text=True, check=check)


def rows(*args):
    return list(csv.DictReader(run(*args).stdout.splitlines(), delimiter="\t"))


class Exports(unittest.TestCase):
    def test_open_preserves_all_unresolved_cases_and_adds_steps(self):
        full = rows()
        unresolved = [r for r in full if r["status"] in {"FAILED", "BLOCKED", "NOT TESTED"}]
        todo = rows("--open")
        self.assertTrue(all(r["journey"] and r["expected"] for r in todo))
        self.assertEqual([{k: r[k] for k in full[0]} for r in todo], unresolved)

    def test_filters_compose(self):
        expected = [r for r in rows("--open") if r["platform"] == "Android" and r["id"] == "LOCK"]
        self.assertEqual(rows("--open", "--platform", "Android", "--journey", "LOCK"), expected)

    def test_unsupported_filters_fail(self):
        for args in [("--platform", "typo"), ("--controls", "--open")]:
            with self.subTest(args=args):
                self.assertNotEqual(run(*args, check=False).returncode, 0)


if __name__ == "__main__":
    unittest.main()
