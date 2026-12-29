import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from totp_replay_monotonicity_guard import validate, _good


class TotpGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(validate(_good()), [])

    def test_wrong_mask_flagged(self):
        self.assertTrue(validate(dict(_good(), truncation_mask=0xFFFFFFFF)))

    def test_replayed_step_flagged(self):
        self.assertTrue(validate(dict(_good(), accepted_time_steps=[100, 100])))

    def test_non_increasing_steps_flagged(self):
        self.assertTrue(validate(dict(_good(), accepted_time_steps=[102, 101])))

    def test_candidate_not_after_last_flagged(self):
        self.assertTrue(validate(dict(_good(), candidate_t=101)))

    def test_wide_window_flagged(self):
        self.assertTrue(validate(dict(_good(), window_steps=5)))

    def test_unbounded_rate_limit_flagged(self):
        self.assertTrue(
            validate(dict(_good(), max_attempts_per_account_per_window=None))
        )

    def test_attempt_past_limit_flagged(self):
        self.assertTrue(validate(dict(_good(), attempts_in_window=99)))


if __name__ == "__main__":
    unittest.main()
