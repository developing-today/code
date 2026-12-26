import sys, unittest, copy
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_orchestration_mill_guard import audit, TRACKS


def rec():
    return {
        "tracks": {
            t: {
                "preserved": True,
                "design_complete": True,
                "implementation_children": [1],
            }
            for t in TRACKS
        },
        "boosts": [{"name": "d", "expiry": "2027-01-01"}],
        "ordering": {
            "stable_total_order": True,
            "deterministic_ties": True,
            "band_hysteresis": True,
        },
        "projection": {"writers": 1, "authenticated_label_normalization": True},
        "implementation_children": [
            {"number": 1, "linked": True, "testable_gate": "t", "landed": True}
        ],
    }


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit(rec()), [])

    def test_track_not_preserved(self):
        r = rec()
        r["tracks"][TRACKS[0]]["preserved"] = False
        self.assertTrue(any("preserved" in f for f in audit(r)))

    def test_design_no_children(self):
        r = rec()
        r["tracks"][TRACKS[1]]["implementation_children"] = []
        self.assertTrue(any("implementation children" in f for f in audit(r)))

    def test_closed_on_design(self):
        r = rec()
        r["epic_closed_on_design_pass"] = True
        self.assertTrue(any("design pass" in f for f in audit(r)))

    def test_merged_scores(self):
        r = rec()
        r["urgency_importance_merged"] = True
        self.assertTrue(any("merged" in f for f in audit(r)))

    def test_boost_no_expiry(self):
        r = rec()
        r["boosts"] = [{"name": "x"}]
        self.assertTrue(any("expiry" in f for f in audit(r)))

    def test_ordering(self):
        r = rec()
        r["ordering"] = {}
        self.assertEqual(len([f for f in audit(r) if f.startswith("ordering")]), 3)

    def test_projection_and_child(self):
        r = rec()
        r["projection"] = {"writers": 2}
        r["implementation_children"] = [{"number": 9}]
        f = audit(r)
        self.assertTrue(any("one writer" in x for x in f))
        self.assertTrue(any("#9" in x for x in f))

    def test_unlanded_child_needs_named_blocker_and_next_action(self):
        """Oracle: an unlanded child is dispositioned only with both fields."""
        child = rec()["implementation_children"][0]
        child["landed"] = False
        disposition = "must be landed or have a named blocker and next action"
        self.assertTrue(
            any(disposition in x for x in audit({"implementation_children": [child]}))
        )

        child["blocker"] = "waiting for the predecessor slice"
        self.assertTrue(
            any(disposition in x for x in audit({"implementation_children": [child]}))
        )

        child["next_action"] = "recheck after the predecessor merges"
        self.assertFalse(
            any(disposition in x for x in audit({"implementation_children": [child]}))
        )


if __name__ == "__main__":
    unittest.main()
