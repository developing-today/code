import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from clippy_campaign_guard import check  # noqa: E402

OK = {
    "baseline_count": 983,
    "previous_count": 983,
    "current_count": 820,
    "deny_warnings_gate": True,
    "crate_level_allows": [],
    "classes": {
        "mechanical": ["clippy::use_self"],
        "judgment": ["clippy::map_err_ignore"],
    },
    "landed_tranches": [
        {
            "pr": 30141,
            "kind": "mechanical",
            "hand_reviewed": True,
            "verification_run": "51650082853",
        }
    ],
}


class TestCampaign(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(check(copy.deepcopy(OK)), [])

    def test_no_baseline(self):
        r = copy.deepcopy(OK)
        r["baseline_count"] = None
        self.assertTrue(any("baseline" in f for f in check(r)))

    def test_above_baseline(self):
        r = copy.deepcopy(OK)
        r["current_count"] = 1000
        self.assertTrue(any("ratchet" in f for f in check(r)))

    def test_increased(self):
        r = copy.deepcopy(OK)
        r["previous_count"] = 800
        self.assertTrue(any("increased" in f for f in check(r)))

    def test_gate_dropped(self):
        r = copy.deepcopy(OK)
        r["deny_warnings_gate"] = False
        self.assertTrue(any("gate" in f for f in check(r)))

    def test_silencing_allow(self):
        r = copy.deepcopy(OK)
        r["crate_level_allows"] = ["clippy::pedantic"]
        self.assertTrue(any("silences" in f for f in check(r)))

    def test_classes_not_split(self):
        r = copy.deepcopy(OK)
        r["classes"] = {"mechanical": []}
        self.assertTrue(any("judgment" in f for f in check(r)))

    def test_tranche_evidence(self):
        r = copy.deepcopy(OK)
        r["landed_tranches"] = [{"kind": "mechanical", "hand_reviewed": False}]
        self.assertEqual(len(check(r)), 3)


if __name__ == "__main__":
    unittest.main()
