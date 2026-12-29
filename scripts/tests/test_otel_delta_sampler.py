import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_delta_sampler import to_delta, sampled, config_findings


class T(unittest.TestCase):
    def test_monotonic_deltas(self):
        d = to_delta([(100, 10), (100, 25), (100, 25)])
        self.assertEqual([x["delta"] for x in d], [None, 15, 0])

    def test_reset_on_decrease(self):
        d = to_delta([(100, 50), (100, 5)])
        self.assertEqual(d[1], {"delta": 5, "reset": True})

    def test_reset_on_start_change(self):
        d = to_delta([(100, 50), (200, 60)])
        self.assertTrue(d[1]["reset"])
        self.assertEqual(d[1]["delta"], 60)

    def test_zero_start_baseline(self):
        self.assertEqual(to_delta([(0, 7)])[0]["delta"], 7)

    def test_sampler_deterministic(self):
        tid = "a" * 32
        self.assertEqual(sampled(tid, ratio=0.5), sampled(tid, ratio=0.5))
        self.assertTrue(sampled(tid, ratio=1.0))

    def test_sampler_ratio_validated(self):
        with self.assertRaises(ValueError):
            sampled("a" * 32, ratio=0)

    def test_config_risks_named(self):
        f = config_findings(
            {
                "cumulative_to_delta": True,
                "sampling_ratio": 0.1,
                "previous_sampling_ratio": 0.5,
                "probabilistic_sampler": True,
                "sampling_seed": "random",
            }
        )
        self.assertEqual(len(f), 3)


if __name__ == "__main__":
    unittest.main()
