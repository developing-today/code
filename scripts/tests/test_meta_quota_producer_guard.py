import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from meta_quota_producer_guard import QuotaProducer, validate


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([QuotaProducer("meta")]), [])

    def test_negative_age(self):
        self.assertTrue(validate([QuotaProducer("meta", last_success_age_hours=-1)]))

    def test_unknown_kind(self):
        self.assertTrue(
            validate(
                [
                    QuotaProducer(
                        "meta",
                        consecutive_failures=1,
                        failure_kind="unknown",
                        reported_healthy=False,
                    )
                ]
            )
        )

    def test_named_kind_ok(self):
        self.assertEqual(
            validate(
                [
                    QuotaProducer(
                        "meta",
                        consecutive_failures=1,
                        failure_kind="auth",
                        reported_healthy=False,
                    )
                ]
            ),
            [],
        )

    def test_repeat_no_escalation(self):
        self.assertTrue(
            validate(
                [
                    QuotaProducer(
                        "meta",
                        consecutive_failures=3,
                        failure_kind="network",
                        reported_healthy=False,
                    )
                ]
            )
        )

    def test_stale_no_degrade(self):
        self.assertTrue(
            validate(
                [
                    QuotaProducer(
                        "meta", last_success_age_hours=12, reported_healthy=False
                    )
                ]
            )
        )

    def test_stale_false_healthy(self):
        self.assertTrue(
            validate(
                [
                    QuotaProducer(
                        "meta", last_success_age_hours=12, consumer_degraded=True
                    )
                ]
            )
        )

    def test_escalated_false_healthy_duplicate(self):
        self.assertTrue(
            validate(
                [
                    QuotaProducer(
                        "meta",
                        consecutive_failures=5,
                        failure_kind="upstream",
                        escalated=True,
                    )
                ]
            )
        )
        self.assertTrue(validate([QuotaProducer("meta"), QuotaProducer("meta")]))


if __name__ == "__main__":
    unittest.main()
