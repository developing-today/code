import sys, unittest

sys.path.insert(0, "scripts")
from pool_candidate_flag_gate import (
    Candidate,
    evaluate,
    ADMIT_TEST,
    BLOCKED_GAP,
    REJECT,
)


def cand(**kw):
    base = dict(
        name="hy4",
        family="flash",
        intelligence_index=34.6,
        seated_rung_ii=28.6,
        door="opencode-go",
        price_in_per_m=0.834,
        price_out_per_m=2.501,
        context_tokens=1_048_576,
        speed_tps=93.5,
        cost_per_task=0.42,
    )
    base.update(kw)
    return Candidate(**base)


class T(unittest.TestCase):
    def test_complete_trade_admits_test_only(self):
        verdict, findings = evaluate(cand())
        self.assertEqual(verdict, ADMIT_TEST)
        self.assertIn("no direct seating", findings[0])

    def test_unmeasured_speed_and_cost_block(self):
        verdict, findings = evaluate(cand(speed_tps=None, cost_per_task=None))
        self.assertEqual(verdict, BLOCKED_GAP)
        self.assertEqual(len(findings), 2)

    def test_small_delta_rejects(self):
        self.assertEqual(evaluate(cand(intelligence_index=29.0))[0], REJECT)

    def test_negative_delta_rejects(self):
        self.assertEqual(evaluate(cand(intelligence_index=20.0))[0], REJECT)

    def test_unmeasured_ii_is_gap_not_reject(self):
        verdict, findings = evaluate(cand(intelligence_index=None))
        self.assertEqual(verdict, BLOCKED_GAP)
        self.assertTrue(any("unmeasured" in f for f in findings))

    def test_missing_door_and_pricing_block(self):
        verdict, findings = evaluate(
            cand(door=None, price_in_per_m=None, context_tokens=None)
        )
        self.assertEqual(verdict, BLOCKED_GAP)
        self.assertEqual(len(findings), 3)

    def test_exact_threshold_admits(self):
        self.assertEqual(evaluate(cand(intelligence_index=30.6))[0], ADMIT_TEST)


if __name__ == "__main__":
    unittest.main()
