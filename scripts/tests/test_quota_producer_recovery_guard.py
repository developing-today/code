import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from quota_producer_recovery_guard import evaluate


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(
            evaluate({"incident_closed": True, "consecutive_successes": 3}), []
        )

    def test_1(self):
        self.assertTrue(
            evaluate(
                {"incident_open": True, "cause": "unknown", "last_success_at": "t"}
            )
        )

    def test_2(self):
        self.assertEqual(
            evaluate(
                {
                    "incident_open": True,
                    "cause": "unknown",
                    "escalated": True,
                    "last_success_at": "t",
                }
            ),
            [],
        )

    def test_3(self):
        self.assertTrue(evaluate({"incident_closed": True, "consecutive_successes": 1}))

    def test_4(self):
        self.assertTrue(evaluate({"reading_age_s": 99999}))

    def test_5(self):
        self.assertEqual(evaluate({"reading_age_s": 99999, "labelled_stale": True}), [])

    def test_6(self):
        self.assertTrue(
            evaluate({"producer_failing": True, "quota_reported_healthy": True})
        )

    def test_7(self):
        self.assertTrue(evaluate({"incident_open": True, "cause": "disk"}))


if __name__ == "__main__":
    unittest.main()
