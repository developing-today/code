import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import pool_flag_test_gate as m


class PoolFlagGateTest(unittest.TestCase):
    def records(self):
        flag, test = m.demo()
        return copy.deepcopy(flag), copy.deepcopy(test)

    def test_demo_adopts(self):
        adopt, reasons = m.evaluate(*self.records())
        self.assertTrue(adopt)
        self.assertEqual(reasons, [])

    def test_no_test_batch_fails_closed(self):
        flag, _ = self.records()
        adopt, reasons = m.evaluate(flag, {})
        self.assertFalse(adopt)
        self.assertTrue(any("not run" in r for r in reasons))

    def test_completion_parity(self):
        flag, test = self.records()
        test["candidate_completion"] = 0.80
        adopt, reasons = m.evaluate(flag, test)
        self.assertFalse(adopt)
        self.assertTrue(any("parity" in r for r in reasons))

    def test_probe_rate_floor(self):
        flag, test = self.records()
        flag["probe_successes"], flag["probe_total"] = 30, 57
        adopt, reasons = m.evaluate(flag, test)
        self.assertFalse(adopt)
        self.assertTrue(any("probe success" in r for r in reasons))

    def test_probe_sample_floor(self):
        flag, test = self.records()
        flag["probe_successes"], flag["probe_total"] = 5, 5
        adopt, reasons = m.evaluate(flag, test)
        self.assertFalse(adopt)
        self.assertTrue(any("too small" in r for r in reasons))

    def test_window_headroom(self):
        flag, test = self.records()
        test["window_headroom_pct"] = 0
        adopt, reasons = m.evaluate(flag, test)
        self.assertFalse(adopt)
        self.assertTrue(any("headroom" in r for r in reasons))

    def test_steward_approval_required(self):
        flag, test = self.records()
        test["steward_approved"] = False
        adopt, reasons = m.evaluate(flag, test)
        self.assertFalse(adopt)
        self.assertTrue(any("steward" in r for r in reasons))


if __name__ == "__main__":
    unittest.main()
