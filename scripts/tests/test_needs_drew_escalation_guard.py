import sys, unittest

sys.path.insert(0, "scripts")
from needs_drew_escalation_guard import evaluate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(
            evaluate(
                answered=True,
                age_s=10,
                duplicate_open_incidents=1,
                closed_readback=True,
            ),
            [],
        )

    def test_answered_not_closed(self):
        self.assertTrue(
            any(
                "not-closed" in f
                for f in evaluate(
                    answered=True,
                    age_s=10,
                    duplicate_open_incidents=1,
                    closed_readback=False,
                )
            )
        )

    def test_fresh_unanswered(self):
        self.assertEqual(
            evaluate(
                answered=False,
                age_s=3600,
                duplicate_open_incidents=1,
                closed_readback=False,
            ),
            [],
        )

    def test_escalate(self):
        self.assertTrue(
            any(
                "escalate" in f
                for f in evaluate(
                    answered=False,
                    age_s=90000,
                    duplicate_open_incidents=1,
                    closed_readback=False,
                )
            )
        )

    def test_critical(self):
        self.assertTrue(
            any(
                "critical" in f
                for f in evaluate(
                    answered=False,
                    age_s=300000,
                    duplicate_open_incidents=1,
                    closed_readback=False,
                )
            )
        )

    def test_duplicates(self):
        self.assertTrue(
            any(
                "duplicate" in f
                for f in evaluate(
                    answered=False,
                    age_s=10,
                    duplicate_open_incidents=2,
                    closed_readback=False,
                )
            )
        )

    def test_age_unknown(self):
        self.assertTrue(
            any(
                "age-unknown" in f
                for f in evaluate(
                    answered=False,
                    age_s=None,
                    duplicate_open_incidents=1,
                    closed_readback=False,
                )
            )
        )

    def test_answered_old_ok(self):
        self.assertEqual(
            evaluate(
                answered=True,
                age_s=999999,
                duplicate_open_incidents=1,
                closed_readback=True,
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
