"""Offline negative controls for the local delivery drill."""
import contextlib
import io
import unittest

from local_cluster import DEVICES, check


class CheckerTests(unittest.TestCase):
    def setUp(self):
        self.enterContext(contextlib.redirect_stdout(io.StringIO()))
        self.report = {
            "devices": DEVICES, "sends": 1, "deliveries_expected": 1, "rejected": 0,
            "retries": 0, "storm_recovery_secs": .2,
            "checker": {"expected": 1, "delivered": 1, "passed": True, "lost": 0,
                        "duplicates": 0, "seq_violations": 0, "fifo_violations": 0},
        }
        self.output = "sends: failed_clients=0\nchecker: unexpected=0 stale_from_earlier_runs=0 end"

    def test_idle_traffic_cannot_pass(self):
        self.report.update(sends=0, deliveries_expected=0)
        self.report["checker"].update(expected=0, delivered=0)
        with self.assertRaises(RuntimeError):
            check(self.report, self.output, "steady")

    def test_each_violation_fails_independently(self):
        for key in ("lost", "duplicates", "seq_violations", "fifo_violations", "delivered"):
            with self.subTest(key=key), self.assertRaises(RuntimeError):
                verdict = dict(self.report["checker"], **{key: 2})
                check(dict(self.report, checker=verdict), self.output, "rolling")

    def test_incomplete_reconnect_and_failed_clients(self):
        with self.assertRaises(RuntimeError):
            check(dict(self.report, storm_recovery_secs=None), self.output, "storm")
        for key in ("failed_clients", "unexpected", "stale_from_earlier_runs"):
            with self.subTest(key=key), self.assertRaises(RuntimeError):
                check(self.report, self.output.replace(key + "=0", key + "=1"), "steady")


if __name__ == "__main__":
    unittest.main()
