import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from roc_module_digest_pin_guard import validate, _good


class DigestPinGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(validate(_good()), [])

    def test_digest_mismatch_flagged(self):
        rec = _good()
        rec["modules"][0]["observed_digest"] = "b" * 64
        self.assertTrue(validate(rec))

    def test_weak_algorithm_flagged(self):
        rec = _good()
        rec["modules"][0]["digest_algorithm"] = "md5"
        self.assertTrue(validate(rec))

    def test_missing_compiler_version_flagged(self):
        rec = _good()
        rec["modules"][0]["compiler_version"] = None
        self.assertTrue(validate(rec))

    def test_malformed_digest_flagged(self):
        rec = _good()
        rec["modules"][0]["recorded_digest"] = "xyz"
        rec["modules"][0]["observed_digest"] = "xyz"
        self.assertTrue(validate(rec))

    def test_divergent_duplicate_flagged(self):
        rec = _good()
        dup = copy.deepcopy(rec["modules"][0])
        dup["recorded_digest"] = dup["observed_digest"] = "c" * 64
        rec["modules"].append(dup)
        self.assertTrue(validate(rec))

    def test_empty_module_list_flagged(self):
        self.assertTrue(validate({"modules": []}))

    def test_unnamed_module_flagged(self):
        rec = _good()
        rec["modules"][0]["name"] = None
        self.assertTrue(validate(rec))


if __name__ == "__main__":
    unittest.main()
