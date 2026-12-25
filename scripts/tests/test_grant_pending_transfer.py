"""Grant pending-transfer tests (#2294)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "grant_pending_transfer.py"
spec = importlib.util.spec_from_file_location("grant_pending_transfer", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class GrantServiceTest(unittest.TestCase):
    def setUp(self):
        self.svc = mod.GrantService(window_seconds=3600)

    def test_register_idempotent_on_key(self):
        a = self.svc.register("h1", "u1", 100, now=0.0)
        b = self.svc.register("h1", "u1", 100, now=10.0)
        self.assertIs(a, b)

    def test_same_key_different_params_conflicts(self):
        self.svc.register("h1", "u1", 100, now=0.0)
        with self.assertRaises(mod.Conflict):
            self.svc.register("h1", "u1", 200, now=0.0)

    def test_vest_then_revest_idempotent_void_conflicts(self):
        g = self.svc.register("h1", "u1", 100, now=0.0)
        self.assertEqual(self.svc.vest(g.grant_id, now=1.0), "posted")
        self.assertEqual(self.svc.vest(g.grant_id, now=2.0), "already_posted")
        with self.assertRaises(mod.Conflict):
            self.svc.void(g.grant_id, now=3.0)

    def test_void_then_vest_conflicts(self):
        g = self.svc.register("h1", "u1", 100, now=0.0)
        self.assertEqual(self.svc.void(g.grant_id, now=1.0), "voided")
        self.assertEqual(self.svc.void(g.grant_id, now=2.0), "already_voided")
        with self.assertRaises(mod.Conflict):
            self.svc.vest(g.grant_id, now=3.0)

    def test_partial_refund_voids_and_reissues_remainder(self):
        g = self.svc.register("h1", "u1", 100, now=0.0)
        reissued = self.svc.partial_refund(g.grant_id, 30, now=1.0)
        self.assertEqual(reissued.amount, 70)
        self.assertEqual(reissued.correction_of, g.grant_id)
        self.assertEqual(self.svc.get(g.grant_id).state, "voided")
        self.assertEqual(reissued.state, "pending")

    def test_partial_refund_bounds(self):
        g = self.svc.register("h1", "u1", 100, now=0.0)
        with self.assertRaises(ValueError):
            self.svc.partial_refund(g.grant_id, 100, now=1.0)
        with self.assertRaises(ValueError):
            self.svc.partial_refund(g.grant_id, 0, now=1.0)

    def test_vest_after_window_expires(self):
        g = self.svc.register("h1", "u1", 100, now=0.0)
        self.assertEqual(self.svc.vest(g.grant_id, now=3601.0), "already_expired")
        self.assertEqual(self.svc.get(g.grant_id).state, "expired")
        with self.assertRaises(mod.Conflict):
            self.svc.void(g.grant_id, now=3602.0)


if __name__ == "__main__":
    unittest.main()
