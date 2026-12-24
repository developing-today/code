import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from conductor_cycle_ledger_guard import evaluate


def cycle(**kw):
    base = {
        "started_at": 0,
        "dispatch": "dispatched",
        "claims": 1,
        "queue_state": "known",
        "claimable_depth": 3,
    }
    base.update(kw)
    return base


def codes(rows):
    return {f["code"] for f in evaluate(rows)}


class T(unittest.TestCase):
    def test_clean_cycles(self):
        rows = [cycle(), cycle(started_at=1200)]
        self.assertEqual(evaluate(rows), [])

    def test_stuck_withheld_ledger(self):
        rows = [
            cycle(
                started_at=i * 1200,
                dispatch="withheld",
                claims=0,
                queue_state="unknown",
                claimable_depth=4,
            )
            for i in range(5)
        ]
        self.assertEqual(
            codes(rows),
            {
                "claimable-work-withheld",
                "withheld-streak-unbounded",
                "withheld-never-escalated",
            },
        )

    def test_withheld_recorded_as_empty(self):
        rows = [
            cycle(
                dispatch="withheld",
                claims=0,
                queue_state="empty",
                claimable_depth=0,
                escalated=True,
            )
        ]
        self.assertEqual(codes(rows), {"withheld-recorded-as-empty-queue"})

    def test_escalated_withheld_ok(self):
        rows = [
            cycle(
                started_at=i * 1200,
                dispatch="withheld",
                claims=0,
                queue_state="unknown",
                claimable_depth=0,
                escalated=True,
            )
            for i in range(2)
        ]
        self.assertEqual(evaluate(rows), [])

    def test_cycle_log_gap(self):
        rows = [cycle(), cycle(started_at=10000)]
        self.assertEqual(codes(rows), {"cycle-log-gap"})

    def test_claims_despite_withheld(self):
        rows = [
            cycle(
                dispatch="withheld",
                claims=2,
                queue_state="unknown",
                claimable_depth=0,
                escalated=True,
            )
        ]
        self.assertEqual(codes(rows), {"claims-despite-withheld-dispatch"})

    def test_streak_resets_on_dispatch(self):
        rows = [
            cycle(
                started_at=i * 1200,
                dispatch="withheld",
                claims=0,
                queue_state="unknown",
                claimable_depth=0,
                escalated=True,
            )
            for i in range(3)
        ]
        rows.append(cycle(started_at=3600))
        self.assertEqual(evaluate(rows), [])

    def test_no_cycles_clean(self):
        self.assertEqual(evaluate([]), [])


if __name__ == "__main__":
    unittest.main()
