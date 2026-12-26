#!/usr/bin/env python3
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from catalogue_regeneration_discipline_guard import evaluate


def good():
    return {
        "registry_hash": "h1",
        "catalogue_source_hash": "h1",
        "rows": [
            {
                "name": "cap-a",
                "kind": "host",
                "evidence_link": "doc/x",
                "targets": {"web": "supported", "android": "unverified"},
            }
        ],
    }


class CatalogueRegenerationDisciplineGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(evaluate(good()), [])

    def test_empty_record_flagged(self):
        self.assertTrue(evaluate({}))

    def test_stale_catalogue_flagged(self):
        rec = good()
        rec["catalogue_source_hash"] = "h0"
        self.assertTrue(any("stale" in f for f in evaluate(rec)))

    def test_hand_edited_flagged(self):
        rec = good()
        rec["hand_edited"] = True
        self.assertTrue(any("hand-edited" in f for f in evaluate(rec)))

    def test_duplicate_row_flagged(self):
        rec = good()
        rec["rows"].append(dict(rec["rows"][0]))
        self.assertTrue(any("duplicate" in f for f in evaluate(rec)))

    def test_unclassified_kind_flagged(self):
        rec = good()
        rec["rows"][0]["kind"] = "unclassified"
        self.assertTrue(any("unclassified" in f for f in evaluate(rec)))

    def test_missing_evidence_flagged(self):
        rec = good()
        rec["rows"][0]["evidence_link"] = ""
        self.assertTrue(any("evidence" in f for f in evaluate(rec)))

    def test_unverified_as_supported_flagged(self):
        rec = good()
        rec["rows"][0]["counts_unverified_as_supported"] = True
        self.assertTrue(any("counts unverified" in f for f in evaluate(rec)))


if __name__ == "__main__":
    unittest.main()
