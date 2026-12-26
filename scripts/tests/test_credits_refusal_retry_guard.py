import sys, unittest

sys.path.insert(0, "scripts")
from credits_refusal_retry_guard import Refusal, validate


def base(**kw):
    d = dict(
        door="antigravity-acp",
        classified_as="credits",
        retries_after_refusal=0,
        owner_alerts=1,
        fallback_considered=True,
        resumed=True,
        balance_rechecked_fresh=True,
        balance_headroom=True,
    )
    d.update(kw)
    return Refusal(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_retry_storm(self):
        self.assertTrue(
            any("retry storm" in x for x in validate([base(retries_after_refusal=9)]))
        )

    def test_unknown_retried_as_transient(self):
        self.assertTrue(
            any(
                "unclassified" in x
                for x in validate(
                    [base(classified_as="unknown", retries_after_refusal=5)]
                )
            )
        )

    def test_owner_not_alerted(self):
        self.assertTrue(
            any("alert the owner" in x for x in validate([base(owner_alerts=0)]))
        )

    def test_owner_alert_spam(self):
        self.assertTrue(
            any("alert once" in x for x in validate([base(owner_alerts=7)]))
        )

    def test_fallback_skipped(self):
        self.assertTrue(
            any("fallback" in x for x in validate([base(fallback_considered=False)]))
        )

    def test_resume_without_recheck(self):
        self.assertTrue(
            any(
                "fresh balance recheck" in x
                for x in validate([base(balance_rechecked_fresh=False)])
            )
        )

    def test_resume_without_headroom(self):
        self.assertTrue(
            any(
                "without balance headroom" in x
                for x in validate([base(balance_headroom=False)])
            )
        )


if __name__ == "__main__":
    unittest.main()
