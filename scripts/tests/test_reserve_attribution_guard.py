import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from reserve_attribution_guard import evaluate


def window(**kw):
    base = {
        "reserve_burn_pp": 0,
        "absorber_burn_pp": 24,
        "telemetry_rows": 260,
        "rows_with_model_hint": 260,
        "consumer_named": True,
        "approved": True,
        "ledger_disposition": "issue-filed",
        "issue_filed": True,
    }
    base.update(kw)
    return base


def codes(w):
    return {f["code"] for f in evaluate(w)}


INCIDENT = window(
    reserve_burn_pp=16,
    absorber_burn_pp=0,
    rows_with_model_hint=0,
    consumer_named=False,
    approved=False,
    ledger_disposition="observation-only",
    issue_filed=False,
)


class T(unittest.TestCase):
    def test_quiet_reserve_clean(self):
        self.assertEqual(evaluate(window()), [])

    def test_incident_window(self):
        self.assertEqual(
            codes(INCIDENT),
            {
                "reserve-burn-unattributed",
                "reserve-burn-without-absorber-overflow",
                "reserve-burn-unapproved",
                "attribution-coverage-low",
                "observation-only-no-issue",
            },
        )

    def test_approved_named_burn_clean(self):
        w = window(reserve_burn_pp=16, absorber_burn_pp=0)
        self.assertEqual(evaluate(w), [])

    def test_small_burn_below_threshold(self):
        w = window(
            reserve_burn_pp=1,
            consumer_named=False,
            approved=False,
            ledger_disposition="observation-only",
            issue_filed=False,
        )
        self.assertEqual(evaluate(w), [])

    def test_burn_without_telemetry(self):
        w = window(reserve_burn_pp=16, telemetry_rows=0, rows_with_model_hint=0)
        self.assertEqual(codes(w), {"burn-without-telemetry"})

    def test_coverage_low_without_burn(self):
        w = window(rows_with_model_hint=10)
        self.assertEqual(codes(w), {"attribution-coverage-low"})

    def test_observation_only_with_issue_filed(self):
        w = window(
            reserve_burn_pp=16, ledger_disposition="observation-only", issue_filed=True
        )
        self.assertEqual(evaluate(w), [])

    def test_unattributed_only(self):
        w = window(reserve_burn_pp=16, consumer_named=False)
        self.assertEqual(codes(w), {"reserve-burn-unattributed"})


if __name__ == "__main__":
    unittest.main()
