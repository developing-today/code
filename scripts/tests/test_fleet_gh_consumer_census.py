import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from fleet_gh_consumer_census import census, decision_gate


def c(*pairs):
    return census([{"name": n, "access": a} for n, a in pairs])


class T(unittest.TestCase):
    def test_classifies_by_kind(self):
        r = c(("queue", "verb"), ("docs", "none"), ("sync", "library"))
        self.assertEqual(r["by_kind"]["verb"], ["queue"])
        self.assertEqual(r["total"], 3)

    def test_raw_gh_is_rotation_leak(self):
        self.assertEqual(c(("dispatch", "raw_gh"))["rotation_leaks"], ["dispatch"])

    def test_unknown_kind_is_finding_not_silently_dropped(self):
        r = c(("x", "carrier_pigeon"))
        self.assertEqual(r["total"], 0)
        self.assertTrue(r["findings"])

    def test_duplicate_consumer_flagged(self):
        r = c(("queue", "verb"), ("queue", "raw_gh"))
        self.assertIn("duplicate_consumer:queue", r["findings"])
        self.assertEqual(r["total"], 1)

    def test_no_decision_while_predecessor_open(self):
        d = decision_gate(["#10972"], c(("queue", "verb")), ["queue"])
        self.assertEqual(d["decision"], "not_yet")
        self.assertEqual(d["blocked_by"], ["#10972"])

    def test_unclassified_census_blocks_decision(self):
        self.assertEqual(decision_gate([], c(("x", "?")), [])["decision"], "not_yet")

    def test_no_in_process_consumers_closes_verb_sufficient(self):
        d = decision_gate([], c(("queue", "verb"), ("dispatch", "raw_gh")), [])
        self.assertEqual(d["decision"], "close_verb_sufficient")
        self.assertEqual(d["rotation_leaks"], ["dispatch"])

    def test_named_in_process_consumers_justify_library(self):
        d = decision_gate([], c(("queue", "verb")), ["queue"])
        self.assertEqual(d["decision"], "build_library")
        self.assertEqual(d["consumer_set"], ["queue"])


if __name__ == "__main__":
    unittest.main()
