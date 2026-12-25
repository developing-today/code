#!/usr/bin/env python3
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from orchestration_freshness_notice_guard import evaluate


def good():
    return {
        "notices": [
            {
                "id": "n1",
                "source": "pm-stack",
                "producer": "orchestration-pass",
                "commit_sha": "abc123",
                "commit_durable": True,
                "commit_at": 100,
                "published_at": 110,
                "pass_outcome": "committed",
                "changes_verified": True,
                "dedupe_key": "pm-stack:abc123",
            }
        ]
    }


class OrchestrationFreshnessNoticeGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(evaluate(good()), [])

    def test_empty_record_flagged(self):
        self.assertTrue(evaluate({}))

    def test_non_owner_producer_flagged(self):
        rec = good()
        rec["notices"][0]["producer"] = "cron-x"
        self.assertTrue(any("non-owner" in f for f in evaluate(rec)))

    def test_not_durable_flagged(self):
        rec = good()
        rec["notices"][0]["commit_durable"] = False
        self.assertTrue(
            any("before the commit was durable" in f for f in evaluate(rec))
        )

    def test_published_before_commit_flagged(self):
        rec = good()
        rec["notices"][0]["published_at"] = 90
        self.assertTrue(any("published before its commit" in f for f in evaluate(rec)))

    def test_failed_pass_flagged(self):
        rec = good()
        rec["notices"][0]["pass_outcome"] = "rolled_back"
        self.assertTrue(any("rolled_back" in f for f in evaluate(rec)))

    def test_unverified_changes_flagged(self):
        rec = good()
        rec["notices"][0]["changes_verified"] = False
        self.assertTrue(any("unverified" in f for f in evaluate(rec)))

    def test_duplicate_dedupe_key_flagged(self):
        rec = good()
        rec["notices"].append(dict(rec["notices"][0], id="n2"))
        self.assertTrue(any("duplicates dedupe" in f for f in evaluate(rec)))


if __name__ == "__main__":
    unittest.main()
