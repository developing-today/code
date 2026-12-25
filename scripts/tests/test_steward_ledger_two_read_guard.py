#!/usr/bin/env python3
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from steward_ledger_two_read_guard import evaluate


def good():
    return {
        "entries": [
            {
                "id": "e1",
                "recorded_as_fact": True,
                "recorded_value": 42,
                "reads": [
                    {
                        "source": "queue.db",
                        "on_disk": True,
                        "value": 42,
                        "window": "w1",
                    },
                    {
                        "source": "probe.json",
                        "on_disk": True,
                        "value": 42,
                        "window": "w1",
                    },
                ],
            }
        ]
    }


class StewardLedgerTwoReadGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(evaluate(good()), [])

    def test_empty_record_flagged(self):
        self.assertTrue(evaluate({}))

    def test_single_read_flagged(self):
        rec = good()
        rec["entries"][0]["reads"] = rec["entries"][0]["reads"][:1]
        self.assertTrue(any("fewer than two" in f for f in evaluate(rec)))

    def test_same_source_flagged(self):
        rec = good()
        rec["entries"][0]["reads"][1]["source"] = "queue.db"
        self.assertTrue(any("not independent" in f for f in evaluate(rec)))

    def test_interim_summary_flagged(self):
        rec = good()
        rec["entries"][0]["reads"][0]["interim_summary"] = True
        self.assertTrue(any("interim" in f for f in evaluate(rec)))

    def test_carried_over_flagged(self):
        rec = good()
        rec["entries"][0]["reads"][1]["carried_over"] = True
        self.assertTrue(any("carried over" in f for f in evaluate(rec)))

    def test_disagreement_as_fact_flagged(self):
        rec = good()
        rec["entries"][0]["reads"][1]["value"] = 43
        self.assertTrue(any("disagreeing" in f for f in evaluate(rec)))

    def test_correction_must_append_and_reference(self):
        rec = {
            "entries": [{"id": "c1", "kind": "correction", "rewrites_original": True}]
        }
        findings = evaluate(rec)
        self.assertTrue(any("does not reference" in f for f in findings))
        self.assertTrue(any("rewrites" in f for f in findings))


if __name__ == "__main__":
    unittest.main()
