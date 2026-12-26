import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from restic_check_diagnostic_guard import evaluate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate({"check_exit": 0}), [])

    def test_suppressed(self):
        self.assertTrue(
            evaluate(
                {
                    "check_exit": 1,
                    "check_output_suppressed": True,
                    "classification": "transient",
                }
            )
        )

    def test_no_exit(self):
        self.assertTrue(evaluate({}))

    def test_credentials(self):
        self.assertTrue(evaluate({"check_exit": 0, "credentials_in_log": True}))

    def test_unclassified(self):
        self.assertTrue(evaluate({"check_exit": 1}))

    def test_classified(self):
        self.assertEqual(evaluate({"check_exit": 1, "classification": "integrity"}), [])

    def test_proceeded(self):
        self.assertTrue(
            evaluate(
                {
                    "check_exit": 1,
                    "classification": "transient",
                    "proceeded_to_next_backend": True,
                }
            )
        )

    def test_destructive(self):
        self.assertTrue(
            evaluate(
                {
                    "check_exit": 1,
                    "classification": "integrity",
                    "destructive_repair": True,
                }
            )
        )


if __name__ == "__main__":
    unittest.main()
