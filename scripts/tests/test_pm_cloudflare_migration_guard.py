import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_cloudflare_migration_guard import (
    FALLBACK_ORDER, migration_state, validate_surface)

GOOD = {"name": "pm-console", "front_doors": 1,
        "fallbacks": FALLBACK_ORDER, "cutover": True,
        "data_plane_proven": True, "rollback_proven": True,
        "laptop_serving_removed": True, "laptop_off_drill_passed": True}

class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_surface(GOOD), [])
    def test_one_front_door(self):
        self.assertIn("not-one-front-door",
                      validate_surface({**GOOD, "front_doors": 2}))
    def test_fallback_order(self):
        self.assertIn("fallback-order-wrong", validate_surface(
            {**GOOD, "fallbacks": list(reversed(FALLBACK_ORDER))}))
    def test_cutover_gates(self):
        f = validate_surface({**GOOD, "data_plane_proven": False,
                              "rollback_proven": False})
        self.assertIn("cutover-before-data-plane-proven", f)
        self.assertIn("cutover-before-rollback-proven", f)
    def test_drill_before_laptop_removal(self):
        self.assertIn("laptop-serving-removed-before-drill",
                      validate_surface({**GOOD,
                                        "laptop_off_drill_passed": False}))
    def test_direct_origin(self):
        self.assertIn("direct-origin-exposed",
                      validate_surface({**GOOD,
                                        "direct_origin_exposed": True}))
    def test_state_complete(self):
        st = migration_state([GOOD, {**GOOD, "name": "pm-queue"}])
        self.assertTrue(st["complete"])
        self.assertEqual(st["cut_over"], 2)
    def test_state_incomplete(self):
        st = migration_state([GOOD, {**GOOD, "name": "x",
                                     "cutover": False}])
        self.assertFalse(st["complete"])
        self.assertFalse(migration_state([])["complete"])

if __name__ == "__main__":
    unittest.main()
