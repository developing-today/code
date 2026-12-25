import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from research_track_evidence_guard import check  # noqa: E402

OK = {
    "claims": [{"id": "c1", "sources": ["doc/x.md"]}],
    "candidate_issues": [{"title": "t", "dedupe_checked": True}],
    "aggregation": {"dissent_preserved": True, "candidate_ids": ["k1"]},
    "book_expansion": [{"path": "book/a.md", "inventory_refs": ["inv-1"]}],
    "build_out": [{"candidate_id": "k1"}],
    "phases_complete": [{"name": "phase-0", "landed_evidence": "PR #1"}],
}


class TestGuard(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(check(copy.deepcopy(OK)), [])

    def test_unsourced_claim(self):
        r = copy.deepcopy(OK)
        r["claims"][0]["sources"] = []
        self.assertTrue(any("no source" in f for f in check(r)))

    def test_summary_only(self):
        r = copy.deepcopy(OK)
        r["claims"][0]["source_is_summary_only"] = True
        self.assertTrue(any("summary" in f for f in check(r)))

    def test_no_dedupe(self):
        r = copy.deepcopy(OK)
        r["candidate_issues"][0]["dedupe_checked"] = False
        self.assertTrue(any("dedupe" in f for f in check(r)))

    def test_duplicate(self):
        r = copy.deepcopy(OK)
        r["candidate_issues"][0]["duplicate_of"] = "#9"
        self.assertTrue(any("duplicates" in f for f in check(r)))

    def test_dissent_flattened(self):
        r = copy.deepcopy(OK)
        r["aggregation"]["dissent_preserved"] = False
        self.assertTrue(any("dissent" in f for f in check(r)))

    def test_chapter_no_inventory(self):
        r = copy.deepcopy(OK)
        r["book_expansion"][0]["inventory_refs"] = []
        self.assertTrue(any("inventory" in f for f in check(r)))

    def test_build_out_unaggregated(self):
        r = copy.deepcopy(OK)
        r["build_out"][0]["candidate_id"] = "nope"
        self.assertTrue(any("not from aggregation" in f for f in check(r)))

    def test_phase_self_report(self):
        r = copy.deepcopy(OK)
        r["phases_complete"][0]["landed_evidence"] = None
        self.assertTrue(any("self-report" in f for f in check(r)))


if __name__ == "__main__":
    unittest.main()
