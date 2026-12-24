import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from tcp_wsopt_tsopt_check import evaluate, required_shift  # noqa: E402


def ev(**kw):
    base = {"bandwidth_mbps": 1000, "rtt_ms": 80, "local_wscale": 9,
            "remote_wscale": 9, "local_timestamps": True,
            "remote_timestamps": True}
    base.update(kw)
    return evaluate(**base)


def codes(r):
    return {f["code"] for f in r["findings"]}


class TestWSopt(unittest.TestCase):
    def test_required_shift(self):
        self.assertEqual(required_shift(65535), 0)
        self.assertEqual(required_shift(10_000_000), 8)
        self.assertEqual(required_shift(10**12), 14)

    def test_good_negotiation_fills_pipe(self):
        r = ev()
        self.assertTrue(r["fills_pipe"])
        self.assertEqual(r["findings"], [])

    def test_one_sided_wscale_disables_scaling(self):
        r = ev(remote_wscale=None)
        self.assertFalse(r["window_scaling"])
        self.assertIn("wscale-not-negotiated", codes(r))

    def test_undersized_shift_flagged(self):
        self.assertIn("wscale-undersized",
                      codes(ev(local_wscale=2, remote_wscale=2)))

    def test_shift_out_of_range(self):
        self.assertIn("wscale-out-of-range", codes(ev(local_wscale=15)))

    def test_asymmetric_timestamps_warn(self):
        r = ev(remote_timestamps=False)
        self.assertFalse(r["timestamps"])
        self.assertIn("tsopt-asymmetric", codes(r))

    def test_small_bdp_needs_no_scaling(self):
        r = ev(bandwidth_mbps=10, rtt_ms=5, local_wscale=None,
               remote_wscale=None)
        self.assertTrue(r["fills_pipe"])
        self.assertNotIn("wscale-not-negotiated", codes(r))

    def test_throughput_cap_reported(self):
        r = ev(local_wscale=None, remote_wscale=None)
        self.assertLess(r["max_throughput_mbps"], 10)


if __name__ == "__main__":
    unittest.main()
