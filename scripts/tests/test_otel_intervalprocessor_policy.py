import sys, unittest

sys.path.insert(0, "scripts")
from otel_intervalprocessor_policy import audit, dpm_estimate

CFG = dict(
    interval_s=60,
    source_interval_s=15,
    pass_through=["gauge"],
    processors=["memory_limiter", "interval", "batch"],
    metric_types=[
        dict(type="sum", temporality="cumulative", monotonic=True, series=400),
        dict(type="gauge", series=100),
    ],
)


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(audit(CFG), [])

    def test_dpm(self):
        self.assertEqual(dpm_estimate(CFG), (2000.0, 800.0))

    def test_upsample_error(self):
        f = audit({**CFG, "interval_s": 5})
        self.assertEqual(f[0][0], "error")

    def test_gauge_not_pass_through(self):
        f = audit({**CFG, "pass_through": []})
        self.assertTrue(any("gauge" in m for _, m in f))

    def test_no_memory_limiter(self):
        f = audit({**CFG, "processors": ["interval"]})
        self.assertTrue(any("memory_limiter" in m for _, m in f))

    def test_delta_error(self):
        cfg = {**CFG, "metric_types": [dict(type="sum", temporality="delta", series=1)]}
        self.assertTrue(any(s == "error" for s, _ in audit(cfg)))

    def test_nonmonotonic_warning(self):
        cfg = {
            **CFG,
            "metric_types": [
                dict(type="sum", temporality="cumulative", monotonic=False, series=1)
            ],
        }
        self.assertTrue(any("non-monotonic" in m for _, m in audit(cfg)))

    def test_bad_interval(self):
        with self.assertRaises(ValueError):
            audit({**CFG, "interval_s": 0})


if __name__ == "__main__":
    unittest.main()
