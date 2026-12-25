"""mcpx backlog ordering tests (#1900)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "mcpx_backlog_order.py"
spec = importlib.util.spec_from_file_location("mcpx_backlog_order", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class BacklogOrderTest(unittest.TestCase):
    CATS = {"testing", "oauth", "bus"}

    def test_order_respects_blockers(self):
        issues = [
            mod.BacklogIssue(93, "testing", (91,)),
            mod.BacklogIssue(91, "testing"),
        ]
        self.assertEqual(mod.topo_order(issues), [91, 93])

    def test_done_satisfies_and_is_omitted(self):
        issues = [
            mod.BacklogIssue(52, "testing", done=True),
            mod.BacklogIssue(97, "testing", (52,)),
        ]
        self.assertEqual(mod.topo_order(issues), [97])

    def test_cycle_is_error_and_raises(self):
        issues = [mod.BacklogIssue(1, "bus", (2,)), mod.BacklogIssue(2, "bus", (1,))]
        self.assertFalse(mod.audit(issues, self.CATS).ok)
        with self.assertRaises(ValueError):
            mod.topo_order(issues)

    def test_collision_needs_owner(self):
        issues = [mod.BacklogIssue(81, "bus", collides=True)]
        self.assertFalse(mod.audit(issues, self.CATS).ok)
        owned = [mod.BacklogIssue(81, "bus", collides=True, collision_owner="bus")]
        self.assertTrue(mod.audit(owned, self.CATS).ok)

    def test_unknown_category_and_duplicate(self):
        issues = [mod.BacklogIssue(1, "nope"), mod.BacklogIssue(1, "bus")]
        errors = mod.audit(issues, self.CATS).errors
        self.assertTrue(any("unknown category" in e for e in errors))
        self.assertTrue(any("duplicate" in e for e in errors))

    def test_missing_blocker_flagged(self):
        issues = [mod.BacklogIssue(5, "oauth", (999,))]
        self.assertFalse(mod.audit(issues, self.CATS).ok)

    def test_category_counts_open_only(self):
        issues = [
            mod.BacklogIssue(1, "bus"),
            mod.BacklogIssue(2, "bus", done=True),
            mod.BacklogIssue(3, "oauth"),
        ]
        self.assertEqual(mod.category_counts(issues), {"bus": 1, "oauth": 1})


if __name__ == "__main__":
    unittest.main()
