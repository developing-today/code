import sys, unittest

sys.path.insert(0, "scripts")
from autoscaler_histogram_recommender_guard import (
    ModelCandidate,
    Recommendation,
    choose_model,
    decay_weight,
    decayed_peak,
    validate,
)


def base(**kw):
    d = dict(workload="svc")
    d.update(kw)
    return Recommendation(**d)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([base()]), [])

    def test_memory_below_trailing_max_oom(self):
        self.assertTrue(
            any("OOM risk" in x for x in validate([base(recommended_mem=512.0)]))
        )

    def test_cpu_below_p95(self):
        self.assertTrue(
            any("below p95" in x for x in validate([base(recommended_cpu=500.0)]))
        )

    def test_bucket_and_half_lives(self):
        findings = validate(
            [base(bucket_minutes=1, cpu_half_life_h=48.0, mem_half_life_h=12.0)]
        )
        self.assertTrue(any("bucket" in x for x in findings))
        self.assertTrue(any("half-lives" in x for x in findings))

    def test_excessive_slack(self):
        self.assertTrue(
            any(
                "slack not minimized" in x
                for x in validate([base(recommended_mem=4096.0)])
            )
        )

    def test_chosen_not_argmin(self):
        self.assertTrue(any("argmin" in x for x in validate([base(chosen_slack=0.30)])))

    def test_oom_kills_require_raise(self):
        self.assertTrue(
            any(
                "not raised" in x
                for x in validate([base(oom_kills_in_window=2, recommended_mem=1024.0)])
            )
        )

    def test_decay_and_choose_helpers(self):
        self.assertEqual(decay_weight(0.0, 12.0), 1.0)
        self.assertEqual(decay_weight(24.0, 12.0), 0.25)
        self.assertEqual(decayed_peak([(0.0, 100.0), (48.0, 160.0)], 48.0), 100.0)
        models = (
            ModelCandidate(0.5, 0.0, 0.01, oom_risk=True),
            ModelCandidate(0.5, 0.1, 0.12),
        )
        self.assertEqual(choose_model(models).slack, 0.12)
        self.assertIsNone(choose_model(models[:1]))


if __name__ == "__main__":
    unittest.main()
