import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from queue_priority_repair_guard import evaluate  # noqa: E402


BASE = {
    "priority": 15,
    "quarantined": True,
    "repair_verdict": "repairable",
    "repair_applied": True,
    "priority_after": 15,
    "expedite_label_present": True,
    "claimable_after_repair": True,
    "last_error": None,
}


class TestGuard(unittest.TestCase):
    def test_repaired_priority_15_healthy(self):
        self.assertEqual(evaluate(BASE), [])

    def test_in_range_unrepairable_is_drift(self):
        self.assertIn(
            "in-range-quarantine-not-repairable",
            evaluate({**BASE, "repair_verdict": "unrepairable"}),
        )

    def test_repair_must_not_mutate_priority(self):
        self.assertIn(
            "repair-mutated-priority", evaluate({**BASE, "priority_after": 20})
        )

    def test_repair_must_keep_expedite_label(self):
        self.assertIn(
            "repair-dropped-expedite-label",
            evaluate({**BASE, "expedite_label_present": False}),
        )

    def test_repair_must_restore_claimability(self):
        self.assertIn(
            "repair-did-not-restore-claimability",
            evaluate({**BASE, "claimable_after_repair": False}),
        )

    def test_retired_scale_error_must_clear(self):
        error = "packet.priority: 15 is not on the design scale"
        self.assertIn(
            "retired-scale-error-persists", evaluate({**BASE, "last_error": error})
        )

    def test_out_of_range_priority_named(self):
        self.assertIn(
            "priority-out-of-range",
            evaluate({**BASE, "priority": 1000, "priority_after": 1000}),
        )

    def test_malformed_priority_fails_closed(self):
        for priority in (None, "15", True, 15.0):
            self.assertEqual(
                evaluate({**BASE, "priority": priority}), ["malformed-priority"]
            )


if __name__ == "__main__":
    unittest.main()
