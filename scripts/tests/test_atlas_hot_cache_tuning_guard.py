import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from atlas_hot_cache_tuning_guard import TuningRound, validate


def make(**kw):
    base = dict(round_id="x1")
    base.update(kw)
    return TuningRound(**base)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([make()]), [])

    def test_counters_per_class_and_tenant(self):
        self.assertTrue(validate([make(counters_per_class_and_tenant=False)]))

    def test_stale_serves_expected_zero(self):
        self.assertTrue(validate([make(stale_serves_expected_zero=False)]))

    def test_cost_avoided_labelled_estimate_with_method(self):
        self.assertTrue(
            validate([make(cost_avoided_labelled_estimate_with_method=False)])
        )

    def test_d1_bytes_vs_quota_reported(self):
        self.assertTrue(validate([make(d1_bytes_vs_quota_reported=False)]))

    def test_counter_window_elapsed(self):
        self.assertTrue(validate([make(counter_window_elapsed=False)]))

    def test_ttl_threshold_weights_from_measured_ratios(self):
        self.assertTrue(
            validate([make(ttl_threshold_weights_from_measured_ratios=False)])
        )

    def test_before_after_values_recorded(self):
        self.assertTrue(validate([make(before_after_values_recorded=False)]))


if __name__ == "__main__":
    unittest.main()
