import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from needs_drew_incident_guard import assess_incident


class NeedsDrewIncidentGuardTests(unittest.TestCase):
    def assess(self, **overrides):
        values = dict(
            ledger_id="proof-1",
            incident_key="needs-drew:proof-1",
            incident_status="closed",
            answer_recorded=True,
            close_attempted=True,
            readback_status="closed",
        )
        values.update(overrides)
        return assess_incident(**values)

    def test_answered_and_closed_ready(self):
        self.assertEqual(self.assess()["status"], "ready")

    def test_answered_but_open_fails(self):
        result = self.assess(incident_status="open", readback_status="open")
        self.assertIn(
            "terminal_question_incident_not_closed_in_readback", result["findings"]
        )

    def test_wrong_key_fails(self):
        self.assertIn(
            "incident_key_mismatch",
            self.assess(incident_key="needs-drew:other")["findings"],
        )

    def test_manual_close_is_not_proof(self):
        result = self.assess(manual_store_write=True)
        self.assertIn(
            "manual_store_write_does_not_prove_answer_close", result["findings"]
        )

    def test_push_after_answer_fails(self):
        self.assertIn(
            "push_after_answer", self.assess(push_after_answer=True)["findings"]
        )

    def test_cancelled_without_answer_can_close(self):
        result = self.assess(answer_recorded=False, task_cancelled_without_answer=True)
        self.assertEqual(result["status"], "ready")

    def test_unanswered_waits(self):
        result = self.assess(
            answer_recorded=False,
            close_attempted=False,
            incident_status="open",
            readback_status="open",
        )
        self.assertEqual(result["status"], "waiting")

    def test_close_before_answer_fails(self):
        result = self.assess(answer_recorded=False)
        self.assertIn(
            "incident_closed_before_answer_or_cancellation", result["findings"]
        )


if __name__ == "__main__":
    unittest.main()
