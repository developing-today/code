import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from roc_tier_transitive_import_guard import validate, _good


class TierTransitiveGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(validate(_good()), [])

    def test_transitive_effectful_reach_flagged(self):
        rec = _good()
        rec["packages"]["roc-rng"]["imports"] = ["id-shell"]
        self.assertTrue(validate(rec))

    def test_direct_effectful_reach_flagged(self):
        rec = _good()
        rec["packages"]["roc-deck"]["imports"] = ["id-shell"]
        self.assertTrue(validate(rec))

    def test_unknown_tier_flagged(self):
        rec = _good()
        rec["packages"]["roc-rng"]["tier"] = "spicy"
        self.assertTrue(validate(rec))

    def test_missing_tier_flagged(self):
        rec = _good()
        rec["packages"]["roc-rng"]["tier"] = None
        self.assertTrue(validate(rec))

    def test_self_import_flagged(self):
        rec = _good()
        rec["packages"]["roc-rng"]["imports"] = ["roc-rng"]
        self.assertTrue(validate(rec))

    def test_unrecorded_import_flagged(self):
        rec = _good()
        rec["packages"]["roc-deck"]["imports"] = ["roc-ghost"]
        self.assertTrue(validate(rec))

    def test_empty_packages_flagged(self):
        self.assertTrue(validate({"packages": {}}))


if __name__ == "__main__":
    unittest.main()
