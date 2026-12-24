import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ecs_workload_preflight import (
    PreflightError, preflight, validate_budget, validate_evidence)

BUDGET = {"entities": 10000, "update_ms": 8.0,
          "entity_iteration": 4.0}
EV = {"fixture": "entity-iteration-query", "guest_version": "1",
      "host_profile": "desktop", "hardware": "x", "runtime": "y",
      "signed": True, "update_ms": 6.0, "entity_iteration": 3.0,
      "access": {"pos": "write", "native": "unknown"}}

class T(unittest.TestCase):
    def test_absent_evidence_unknown(self):
        v = preflight(["ecs"], ["ecs"], BUDGET)
        self.assertEqual(v["budget"], "unknown")
        self.assertEqual(v["functional"], "compatible")
    def test_functional_distinct_from_budget(self):
        v = preflight(["ecs", "net"], ["ecs"], BUDGET,
                      {**EV, "entity_iteration": 9.0})
        self.assertEqual(v["functional"], "incompatible")
        self.assertEqual(v["missing"], ["net"])
        self.assertEqual(v["budget"], "over_budget")
    def test_limiting_dimension_named(self):
        v = preflight([], [], BUDGET, {**EV, "update_ms": 20.0,
                                       "entity_iteration": 9.0})
        self.assertEqual(v["limiting_dimension"], "update_ms")
    def test_refresh_never_moves_verdict(self):
        self.assertEqual(preflight([], [], BUDGET, EV, 60),
                         preflight([], [], BUDGET, EV, 240))
    def test_unmeasured_dimension_unknown(self):
        ev = {k: v for k, v in EV.items()
              if k != "entity_iteration"}
        v = preflight([], [], BUDGET, ev)
        self.assertEqual(v["budget"], "unknown")
        self.assertEqual(v["limiting_dimension"],
                         "entity_iteration")
    def test_unsigned_evidence_refused(self):
        with self.assertRaises(PreflightError):
            validate_evidence({**EV, "signed": False})
        with self.assertRaises(PreflightError):
            validate_evidence({**EV, "access": {"x": "maybe"}})
    def test_budget_bounds(self):
        for bad in ({"entities": 0, "update_ms": 8},
                    {"entities": 10, "update_ms": -1},
                    {"entities": True, "update_ms": 8}):
            with self.assertRaises(PreflightError):
                validate_budget(bad)
        v = preflight([], [], BUDGET, EV)
        self.assertEqual(v["budget"], "within_budget")
        self.assertEqual(v["unknown_access"], ["native"])

if __name__ == "__main__":
    unittest.main()
