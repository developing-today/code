import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from udp_transport_checklist import (  # noqa: E402
    RtoEstimator,
    check_config,
    stable_source_port,
)

GOOD = {
    "initial_rto_seconds": 1.0,
    "karn_exclusion": True,
    "dscp_values": [46],
    "ecmp_hash_includes_source_port": True,
}


class TestUdpChecklist(unittest.TestCase):
    def test_initial_rto_one_second(self):
        self.assertEqual(RtoEstimator().rto, 1.0)

    def test_karn_excludes_retransmitted(self):
        est = RtoEstimator()
        self.assertTrue(est.sample(0.1))
        rto = est.rto
        self.assertFalse(est.sample(9.0, retransmitted=True))
        self.assertEqual(est.rto, rto)
        self.assertEqual(est.samples_excluded, 1)

    def test_timeout_backoff_capped(self):
        est = RtoEstimator()
        for _ in range(20):
            est.on_timeout()
        self.assertEqual(est.rto, 60.0)

    def test_estimator_converges(self):
        est = RtoEstimator()
        for _ in range(50):
            est.sample(0.2)
        self.assertAlmostEqual(est.srtt, 0.2, places=3)
        self.assertLess(est.rto, 1.0)

    def test_stable_port_same_flow(self):
        key = ("10.0.0.1", "10.0.0.2", 443, 17)
        self.assertEqual(stable_source_port(key), stable_source_port(key))
        self.assertTrue(49152 <= stable_source_port(key) <= 65535)

    def test_stable_port_spreads(self):
        ports = {stable_source_port(("a", i)) for i in range(200)}
        self.assertGreater(len(ports), 150)

    def test_good_config_clean(self):
        self.assertEqual(check_config(GOOD), [])

    def test_bad_config_findings(self):
        bad = {
            "initial_rto_seconds": 0.1,
            "karn_exclusion": False,
            "dscp_values": [0, 46],
            "source_port_per_packet_random": True,
        }
        findings = check_config(bad)
        self.assertEqual(len(findings), 5)

    def test_missing_initial_rto_flagged(self):
        cfg = dict(GOOD)
        del cfg["initial_rto_seconds"]
        self.assertEqual(len(check_config(cfg)), 1)


if __name__ == "__main__":
    unittest.main()
