"""Project Area/Status inheritance tests (#1262)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "project_area_inherit.py"
spec = importlib.util.spec_from_file_location("project_area_inherit", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

Item = mod.Item


class InheritTest(unittest.TestCase):
    def test_child_inherits_area_and_status(self):
        items = [
            Item(1080, area="lab-cluster", area_explicit=True, status="Todo"),
            Item(1094, parent=1080),
        ]
        result = mod.plan(items)
        self.assertEqual(
            [(c["field"], c["to"]) for c in result["changes"]],
            [("area", "lab-cluster"), ("status", "Todo")],
        )

    def test_explicit_area_never_clobbered(self):
        items = [
            Item(1080, area="lab-cluster", area_explicit=True, status="Todo"),
            Item(1095, parent=1080, area="docs", area_explicit=True, status="Done"),
        ]
        self.assertEqual(mod.plan(items)["changes"], [])

    def test_stale_inherited_area_refreshed(self):
        items = [
            Item(1080, area="lab-cluster", area_explicit=True, status="Todo"),
            Item(1096, parent=1080, area="old-area", status="Todo"),
        ]
        changes = mod.plan(items)["changes"]
        self.assertEqual(
            [(c["from"], c["to"]) for c in changes], [("old-area", "lab-cluster")]
        )

    def test_grandchild_inherits_through_parent(self):
        items = [
            Item(1, area="lab-cluster", area_explicit=True, status="Todo"),
            Item(2, parent=1, status="Todo"),
            Item(3, parent=2, status="Todo"),
        ]
        changes = mod.plan(items)["changes"]
        self.assertEqual({c["number"] for c in changes}, {2, 3})
        self.assertTrue(all(c["source"] == 1 for c in changes))

    def test_idempotent_second_run_empty(self):
        items = [Item(1080, area="lab-cluster", area_explicit=True, status="Todo")]
        items += [Item(n, parent=1080) for n in range(1094, 1107)]
        first = mod.plan(items)
        self.assertEqual(len(first["changes"]), 26)
        self.assertEqual(
            mod.plan(mod.apply_changes(items, first["changes"]))["changes"], []
        )

    def test_missing_parent_and_cycle_warn_not_crash(self):
        items = [Item(1, parent=99), Item(2, parent=3), Item(3, parent=2)]
        result = mod.plan(items)
        self.assertEqual(result["changes"], [])
        self.assertEqual(len(result["warnings"]), 3)

    def test_missing_status_everywhere_warns(self):
        items = [Item(1, area="lab-cluster", area_explicit=True), Item(2, parent=1)]
        result = mod.plan(items)
        self.assertIn("Status missing", result["warnings"][0])


if __name__ == "__main__":
    unittest.main()
