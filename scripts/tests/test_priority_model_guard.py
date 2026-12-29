import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from priority_model_guard import check, band


def good():
    return {
        "urgency": 1000,
        "importance": "normal",
        "effective_pressure": 900,
        "dispatch_directive": "queue",
        "movements": [
            {
                "reason": "r",
                "confidence": 0.9,
                "before": 1100,
                "after": 1000,
                "evidence": "e",
            }
        ],
    }


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check(good()), [])

    def test_bands(self):
        self.assertEqual(band(0), "emergency")
        self.assertEqual(band(1000), "standard")
        self.assertEqual(band(9999), "cold")

    def test_missing_field(self):
        g = good()
        del g["importance"]
        self.assertTrue(check(g))

    def test_overwrite(self):
        g = good()
        g["intrinsic_overwritten_by_derived"] = True
        self.assertTrue(check(g))

    def test_renumber(self):
        g = good()
        g["renumbered_without_mapping"] = True
        self.assertTrue(check(g))

    def test_boost(self):
        g = good()
        g["boost"] = {}
        self.assertTrue(check(g))

    def test_aged_critical(self):
        g = good()
        g["aged_to_critical"] = True
        self.assertTrue(check(g))

    def test_two_moves(self):
        self.assertTrue(check(good(), sweep_moves=2))


if __name__ == "__main__":
    unittest.main()
