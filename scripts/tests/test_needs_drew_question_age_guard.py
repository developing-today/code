import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from needs_drew_question_age_guard import NeedsDrewQuestion, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([NeedsDrewQuestion("led-1")]), [])

    def test_old_unanswered(self):
        self.assertTrue(validate([NeedsDrewQuestion("led-1", age_hours=200)]))

    def test_old_escalated_ok(self):
        self.assertEqual(
            validate([NeedsDrewQuestion("led-1", age_hours=200, escalated=True)]), []
        )

    def test_duplicate_open(self):
        self.assertTrue(
            validate([NeedsDrewQuestion("led-1"), NeedsDrewQuestion("led-1")])
        )

    def test_answered_still_open(self):
        self.assertTrue(
            validate(
                [
                    NeedsDrewQuestion(
                        "led-1",
                        state="answered",
                        answered_by="drewry",
                        still_alerting=False,
                    )
                ]
            )
        )

    def test_answered_no_answerer(self):
        self.assertTrue(
            validate(
                [
                    NeedsDrewQuestion(
                        "led-1",
                        state="answered",
                        incident_closed=True,
                        still_alerting=False,
                    )
                ]
            )
        )

    def test_answered_clean(self):
        self.assertEqual(
            validate(
                [
                    NeedsDrewQuestion(
                        "led-1",
                        state="answered",
                        answered_by="drewry",
                        incident_closed=True,
                        still_alerting=False,
                    )
                ]
            ),
            [],
        )

    def test_cancelled_alerting_and_bad_state(self):
        self.assertTrue(validate([NeedsDrewQuestion("led-1", state="cancelled")]))
        self.assertTrue(validate([NeedsDrewQuestion("led-1", state="weird")]))


if __name__ == "__main__":
    unittest.main()
