import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from pm_dispatch_upstream_health_guard import evaluate


class T(unittest.TestCase):
    def test_0(self):
        self.assertEqual(evaluate({"status": 200}), [])

    def test_1(self):
        self.assertTrue(evaluate({"status": 502}))

    def test_2(self):
        self.assertTrue(
            evaluate(
                {
                    "status": 502,
                    "classified_upstream": True,
                    "retries": 9,
                    "circuit_breaker_open": True,
                }
            )
        )

    def test_3(self):
        self.assertTrue(
            evaluate({"status": 502, "classified_upstream": True, "retries": 3})
        )

    def test_4(self):
        self.assertEqual(
            evaluate(
                {
                    "status": 502,
                    "classified_upstream": True,
                    "retries": 3,
                    "circuit_breaker_open": True,
                }
            ),
            [],
        )

    def test_5(self):
        self.assertTrue(evaluate({"sync_dead_s": 999999}))

    def test_6(self):
        self.assertTrue(evaluate({"retry_after_ignored": True}))

    def test_7(self):
        self.assertTrue(
            evaluate(
                {"status": 502, "classified_upstream": True, "reported_healthy": True}
            )
        )


if __name__ == "__main__":
    unittest.main()
