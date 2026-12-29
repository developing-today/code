import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from conductor_enrollment_freshness_guard import evaluate


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(
            evaluate({"enrolled_identity": "c", "heartbeat_age_s": 10}), []
        )

    def test_1(self):
        self.assertTrue(evaluate({"heartbeat_age_s": 10}))

    def test_2(self):
        self.assertTrue(
            evaluate(
                {
                    "enrolled_identity": "c",
                    "credential_expired": True,
                    "heartbeat_age_s": 10,
                }
            )
        )

    def test_3(self):
        self.assertTrue(evaluate({"enrolled_identity": "c"}))

    def test_4(self):
        self.assertTrue(evaluate({"enrolled_identity": "c", "heartbeat_age_s": 9999}))

    def test_5(self):
        self.assertTrue(
            evaluate(
                {
                    "enrolled_identity": "c",
                    "heartbeat_age_s": 10,
                    "withheld_cycles": 9,
                    "withhold_reason": "x",
                }
            )
        )

    def test_6(self):
        self.assertTrue(
            evaluate(
                {"enrolled_identity": "c", "heartbeat_age_s": 10, "withheld_cycles": 1}
            )
        )

    def test_7(self):
        self.assertTrue(
            evaluate(
                {
                    "enrolled_identity": "c",
                    "heartbeat_age_s": 10,
                    "borrowed_identity": True,
                }
            )
        )


if __name__ == "__main__":
    unittest.main()
