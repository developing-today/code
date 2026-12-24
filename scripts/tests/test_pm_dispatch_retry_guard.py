import sys, unittest

sys.path.insert(0, "scripts")
from pm_dispatch_retry_guard import evaluate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(
            evaluate(
                status=200, attempt=1, dedupe_key="k", backoff_s=0, consecutive_502=0
            ),
            [],
        )

    def test_no_key(self):
        self.assertTrue(
            any(
                "dedupe" in f
                for f in evaluate(
                    status=502,
                    attempt=1,
                    dedupe_key=None,
                    backoff_s=0,
                    consecutive_502=1,
                )
            )
        )

    def test_key_ok(self):
        self.assertEqual(
            evaluate(
                status=502, attempt=1, dedupe_key="k", backoff_s=0, consecutive_502=1
            ),
            [],
        )

    def test_budget(self):
        self.assertTrue(
            any(
                "budget" in f
                for f in evaluate(
                    status=502,
                    attempt=4,
                    dedupe_key="k",
                    backoff_s=30,
                    consecutive_502=1,
                )
            )
        )

    def test_backoff(self):
        self.assertTrue(
            any(
                "backoff" in f
                for f in evaluate(
                    status=502,
                    attempt=2,
                    dedupe_key="k",
                    backoff_s=1,
                    consecutive_502=1,
                )
            )
        )

    def test_backoff_ok(self):
        self.assertEqual(
            evaluate(
                status=502, attempt=2, dedupe_key="k", backoff_s=10, consecutive_502=1
            ),
            [],
        )

    def test_upstream_down(self):
        self.assertTrue(
            any(
                "upstream-down" in f
                for f in evaluate(
                    status=502,
                    attempt=1,
                    dedupe_key="k",
                    backoff_s=0,
                    consecutive_502=5,
                )
            )
        )

    def test_no_status(self):
        self.assertTrue(
            evaluate(
                status=None, attempt=1, dedupe_key="k", backoff_s=0, consecutive_502=0
            )
        )


if __name__ == "__main__":
    unittest.main()
