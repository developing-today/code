import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from roc_extraction_consumer_guard import validate, _good


class ExtractionConsumerGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(validate(_good()), [])

    def test_stale_pin_flagged(self):
        rec = _good()
        rec["consumers"][0]["pinned_version"] = "0.9.0"
        self.assertTrue(validate(rec))

    def test_vendored_copy_flagged(self):
        rec = _good()
        rec["consumers"][0]["imports"] = "local-deck-copy"
        self.assertTrue(validate(rec))

    def test_orphan_entry_flagged(self):
        rec = _good()
        rec["consumers"] = []
        self.assertTrue(validate(rec))

    def test_unknown_package_flagged(self):
        rec = _good()
        rec["consumers"][0]["package"] = "roc-nope"
        self.assertTrue(validate(rec))

    def test_deprecated_entry_consumer_flagged(self):
        rec = _good()
        rec["entries"][0]["deprecated"] = True
        self.assertTrue(validate(rec))

    def test_empty_catalogue_flagged(self):
        self.assertTrue(validate({"entries": [], "consumers": []}))

    def test_second_orphan_named(self):
        rec = _good()
        rec["entries"].append(
            {"package": "roc-rng", "version": "2.0.0", "deprecated": False}
        )
        self.assertTrue(any("roc-rng" in f for f in validate(rec)))


if __name__ == "__main__":
    unittest.main()
