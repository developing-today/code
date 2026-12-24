import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pool_support_line import (PoolError, render_picker, set_effort,
                               support_line)

POOL = {"name": "workhorse", "kind": "opencode-route", "models": [
    {"efforts": ["medium", "low"], "capabilities": ["tools"]},
    {"efforts": ["high", "low"], "capabilities": ["vision", "tools"]}]}

class T(unittest.TestCase):
    def test_one_line_efforts_and_capability_union(self):
        out = support_line(POOL)
        self.assertEqual(out["line"],
                         "Support: low, medium, high · tools, vision")
        self.assertNotIn("\n", out["line"])
    def test_effort_order_canonical_not_input_order(self):
        pool = {"name": "p", "models": [
            {"efforts": ["xhigh", "low"], "capabilities": []}]}
        self.assertEqual(support_line(pool)["efforts"], ["low", "xhigh"])
    def test_no_measured_data_no_fabricated_claim(self):
        pool = {"name": "p", "models": [
            {"efforts": [], "capabilities": ["tools"]}]}
        out = support_line(pool)
        self.assertIsNone(out["line"])
        self.assertIn("no-measured-effort-data", out["finding"])
    def test_unknown_effort_refused(self):
        pool = {"name": "p", "models": [{"efforts": ["turbo"]}]}
        with self.assertRaises(PoolError):
            support_line(pool)
    def test_set_effort_supported_rung(self):
        self.assertTrue(set_effort(POOL, "medium")["settable"])
    def test_set_effort_unsupported_names_supported(self):
        with self.assertRaises(PoolError) as cm:
            set_effort(POOL, "xhigh")
        self.assertIn("low, medium, high", str(cm.exception))
    def test_set_effort_route_pools_only(self):
        pool = dict(POOL, kind="other")
        with self.assertRaises(PoolError):
            set_effort(pool, "low")
    def test_duplicate_pools_refused(self):
        with self.assertRaises(PoolError):
            render_picker([POOL, POOL])
        self.assertEqual(len(render_picker([POOL])), 1)

if __name__ == "__main__":
    unittest.main()
