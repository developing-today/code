import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from keyring_session_unlock_guard import evaluate


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(
            evaluate({"daemon_restarted": True, "unlock_attempted": True}), []
        )

    def test_1(self):
        self.assertTrue(evaluate({"daemon_restarted": True}))

    def test_2(self):
        self.assertTrue(evaluate({"locked": True}))

    def test_3(self):
        self.assertTrue(evaluate({"locked": True, "locked_duration_s": 9999}))

    def test_4(self):
        self.assertEqual(evaluate({"locked": True, "locked_duration_s": 10}), [])

    def test_5(self):
        self.assertTrue(evaluate({"blocked_consumers": ["agy"]}))

    def test_6(self):
        self.assertTrue(evaluate({"unlock_source": "plaintext_file"}))

    def test_7(self):
        self.assertTrue(
            evaluate(
                {
                    "locked": True,
                    "locked_duration_s": 10,
                    "consumers_reported_healthy": True,
                }
            )
        )


if __name__ == "__main__":
    unittest.main()
