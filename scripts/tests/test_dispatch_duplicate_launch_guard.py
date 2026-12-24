import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from dispatch_duplicate_launch_guard import evaluate


def launch(**kw):
    base = {
        "task_id": "t1",
        "session_id": "s1",
        "launched_at": 0,
        "claim_id": "c1",
        "idempotency_key": "k1",
        "prompt_status": "acked",
    }
    base.update(kw)
    return base


def codes(rows):
    return {f["code"] for f in evaluate(rows)}


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(evaluate([launch()]), [])

    def test_duplicate_in_window(self):
        self.assertEqual(
            codes(
                [
                    launch(),
                    launch(session_id="s2", launched_at=60, idempotency_key="k2"),
                ]
            ),
            {"duplicate-launch"},
        )

    def test_relaunch_after_window_ok(self):
        self.assertEqual(
            evaluate(
                [
                    launch(),
                    launch(session_id="s2", launched_at=1000, idempotency_key="k2"),
                ]
            ),
            [],
        )

    def test_same_session_retry_ok(self):
        self.assertEqual(evaluate([launch(), launch(launched_at=60)]), [])

    def test_without_claim(self):
        self.assertEqual(codes([launch(claim_id=None)]), {"launch-without-claim"})

    def test_missing_key(self):
        self.assertEqual(
            codes([launch(idempotency_key=None)]), {"missing-idempotency-key"}
        )

    def test_key_replayed_other_session(self):
        self.assertIn(
            "idempotency-key-replayed",
            codes([launch(), launch(session_id="s2", launched_at=1000)]),
        )

    def test_ambiguous_timeout_relaunch(self):
        rows = [
            launch(prompt_status="timeout"),
            launch(session_id="s2", launched_at=1000, idempotency_key="k2"),
        ]
        self.assertEqual(codes(rows), {"ambiguous-timeout-relaunch"})

    def test_verified_timeout_relaunch_ok(self):
        rows = [
            launch(prompt_status="timeout"),
            launch(
                session_id="s2",
                launched_at=1000,
                idempotency_key="k2",
                verified_prior=True,
            ),
        ]
        self.assertEqual(evaluate(rows), [])


if __name__ == "__main__":
    unittest.main()
