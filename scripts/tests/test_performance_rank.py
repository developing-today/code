import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import performance_rank as pr  # noqa: E402

BASE = {"wasm_memory_mib": 8, "tick_fuel_millions": 0.5,
        "blob_download_mib": 0.5, "media_complexity": 5}


class PerformanceRankTest(unittest.TestCase):
    def test_all_small_is_excellent(self):
        self.assertEqual(pr.rank_for(BASE), "excellent")

    def test_worst_metric_wins(self):
        self.assertEqual(pr.rank_for({**BASE, "wasm_memory_mib": 100}), "poor")
        self.assertEqual(pr.rank_for({**BASE, "media_complexity": 101}),
                         "very_poor")

    def test_ceiling_boundary_is_inclusive(self):
        self.assertEqual(pr.rank_for({**BASE, "wasm_memory_mib": 16}),
                         "excellent")
        self.assertEqual(pr.rank_for({**BASE, "wasm_memory_mib": 17}), "good")

    def test_missing_unknown_and_negative_rejected(self):
        with self.assertRaises(ValueError):
            pr.rank_for({"wasm_memory_mib": 1})
        with self.assertRaises(ValueError):
            pr.rank_for({**BASE, "triangles": 1})
        with self.assertRaises(ValueError):
            pr.rank_for({**BASE, "tick_fuel_millions": -1})
        with self.assertRaises(ValueError):
            pr.rank_for({**BASE, "tick_fuel_millions": True})

    def test_self_always_renders(self):
        self.assertEqual(pr.shield_decision("very_poor", "self")[0], "render")

    def test_unknown_peer_shield(self):
        self.assertEqual(pr.shield_decision("good", "unknown")[0], "render")
        self.assertEqual(pr.shield_decision("poor", "unknown")[0],
                         "substitute")
        self.assertEqual(pr.shield_decision("very_poor", "unknown")[0],
                         "block")

    def test_friend_and_trusted_degrade_below_minimum(self):
        self.assertEqual(pr.shield_decision("medium", "friend")[0], "render")
        self.assertEqual(pr.shield_decision("poor", "friend")[0], "degrade")
        self.assertEqual(
            pr.shield_decision("poor", "trusted", min_rank="poor")[0],
            "render")
        with self.assertRaises(ValueError):
            pr.shield_decision("good", "cousin")


if __name__ == "__main__":
    unittest.main()
