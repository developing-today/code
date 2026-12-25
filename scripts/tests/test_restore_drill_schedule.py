import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from restore_drill_schedule import DrillPolicy  # noqa: E402


class RestoreDrillScheduleTest(unittest.TestCase):
    def setUp(self):
        self.pol = DrillPolicy(cadence=1000, grace=200, adopt_window=100)

    def test_never_drilled_alarms(self):
        status, why = self.pol.status("w", None, None, False, now=0)
        self.assertEqual(status, "alarm")
        self.assertIn("no successful", why)

    def test_current_drill_ok(self):
        self.assertEqual(self.pol.status("w", 0, 0, True, now=500)[0], "ok")

    def test_due_after_cadence(self):
        due = self.pol.next_due("w", 0)
        self.assertEqual(self.pol.status("w", 0, 0, True, now=due)[0], "due")

    def test_alarm_after_cadence_plus_grace(self):
        due = self.pol.next_due("w", 0)
        self.assertEqual(self.pol.status("w", 0, 0, True, now=due + 201)[0], "alarm")

    def test_failed_drill_retry_then_alarm(self):
        self.assertEqual(self.pol.status("w", 0, 900, False, now=1000)[0], "due")
        self.assertEqual(self.pol.status("w", 0, 900, False, now=1200)[0], "alarm")

    def test_jitter_deterministic_and_bounded(self):
        dues = {self.pol.next_due(f"world-{i}", 0) for i in range(50)}
        self.assertTrue(all(1000 <= d <= 1100 for d in dues))
        self.assertGreater(len(dues), 1)  # not lockstep
        self.assertEqual(
            self.pol.next_due("world-1", 0), self.pol.next_due("world-1", 0)
        )

    def test_adoption_gates(self):
        ok, _ = self.pol.may_adopt("w", 900, "abc", "abc", "retired", None, now=1000)
        self.assertTrue(ok)
        # Healthy source: split-brain refusal.
        self.assertFalse(
            self.pol.may_adopt("w", 900, "abc", "abc", "healthy", None, now=1000)[0]
        )
        # Checksum mismatch.
        self.assertFalse(
            self.pol.may_adopt("w", 900, "abc", "xyz", "retired", None, now=1000)[0]
        )
        # Stale drill.
        self.assertFalse(
            self.pol.may_adopt("w", 0, "abc", "abc", "retired", None, now=5000)[0]
        )

    def test_adoption_requires_two_present_checksums(self):
        for drill, head in [(None, None), ("", ""), (" ", " "), (None, "abc")]:
            with self.subTest(drill=drill, head=head):
                ok, why = self.pol.may_adopt(
                    "w", 900, drill, head, "retired", None, now=1000
                )
                self.assertFalse(ok)
                self.assertIn("checksums are required", why)

    def test_adoption_does_not_count_a_future_drill_as_current(self):
        ok, why = self.pol.may_adopt(
            "w", 1001, "abc", "abc", "retired", None, now=1000
        )
        self.assertFalse(ok)
        self.assertIn("in the future", why)
        self.assertTrue(
            self.pol.may_adopt("w", 1000, "abc", "abc", "retired", None, now=1000)[0]
        )

    def test_adoption_unreachable_window(self):
        self.assertFalse(
            self.pol.may_adopt("w", 900, "abc", "abc", "unreachable", 950, now=1000)[0]
        )
        self.assertTrue(
            self.pol.may_adopt("w", 900, "abc", "abc", "unreachable", 800, now=1000)[0]
        )


if __name__ == "__main__":
    unittest.main()
