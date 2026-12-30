"""TigerBeetle cluster gate tests (#2292)."""

import importlib.util
import sys
import unittest
from itertools import combinations
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "tigerbeetle_cluster_gate.py"
spec = importlib.util.spec_from_file_location("tigerbeetle_cluster_gate", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

SITES = ["a", "b", "c"]


def mesh(p95=2.0, hours=24.0):
    return [
        mod.Measurement(a, b, 1.0, p95, p95 + 1.0, hours)
        for a, b in combinations(SITES, 2)
    ]


def replicas():
    return [
        mod.Replica(site, provider)
        for site, provider in [
            ("a", "p1"),
            ("a", "p1"),
            ("b", "p2"),
            ("b", "p2"),
            ("c", "p3"),
            ("c", "p3"),
        ]
    ]


class TigerBeetleGateTest(unittest.TestCase):
    def test_complete_mesh_passes(self):
        result = mod.rtt_gate(SITES, mesh())
        self.assertTrue(result["pass"], result)
        self.assertEqual(result["slowest_p95_ms"], 2.0)

    def test_missing_pair_fails(self):
        result = mod.rtt_gate(SITES, mesh()[:2])
        self.assertFalse(result["pass"])
        self.assertTrue(any("missing" in p for p in result["problems"]))

    def test_short_window_and_slow_p95_fail(self):
        self.assertFalse(mod.rtt_gate(SITES, mesh(hours=12.0))["pass"])
        slow = mod.rtt_gate(SITES, mesh(p95=40.0))
        self.assertTrue(any("re-pick" in p for p in slow["problems"]))

    def test_placement_shape_enforced(self):
        self.assertEqual(mod.placement_problems(replicas()), [])
        self.assertTrue(mod.placement_problems(replicas()[:5]))
        one_provider = [mod.Replica(r.site, "p1") for r in replicas()]
        self.assertTrue(
            any("3 cloud" in p for p in mod.placement_problems(one_provider))
        )

    def test_hardware_rules_enforced(self):
        bad = replicas()
        bad[0] = mod.Replica("a", "p1", nvme=False, linux=(5, 4))
        problems = mod.placement_problems(bad)
        self.assertTrue(any("NVMe" in p for p in problems))
        self.assertTrue(any("5.6" in p for p in problems))

    def test_production_format_gated_rehearsal_not(self):
        rehearsal = mod.format_gate(
            SITES, mesh(), replicas(), False, False, production=False
        )
        self.assertTrue(rehearsal["allowed"])
        production = mod.format_gate(
            SITES, mesh(), replicas(), False, False, production=True
        )
        self.assertFalse(production["allowed"])
        self.assertEqual(len(production["problems"]), 2)
        cleared = mod.format_gate(
            SITES, mesh(), replicas(), True, True, production=True
        )
        self.assertTrue(cleared["allowed"])

    def test_replacement_needs_quorum(self):
        plan = mod.replacement_plan(6, 5)
        self.assertTrue(plan["allowed"])
        self.assertEqual(plan["quorum"], 4)
        self.assertIn("balances intact", plan["steps"][-1])
        refused = mod.replacement_plan(6, 3)
        self.assertFalse(refused["allowed"])


if __name__ == "__main__":
    unittest.main()
