import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from blake3_hot_path_guard import Path as P, evaluate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(P(1024**3, 500.0, 50.0, True)), [])

    def test_cpu(self):
        self.assertIn("hash-cpu-exceeds-budget", evaluate(P(1024**3, 9.0, 50.0, False)))

    def test_purejs(self):
        self.assertIn(
            "pure-js-hot-path-on-gib-stream", evaluate(P(1024**3, 9.0, 50.0, False))
        )

    def test_unmeasured(self):
        self.assertIn("throughput-unmeasured", evaluate(P(10, None, 50.0, True)))

    def test_range(self):
        self.assertIn("range-p95-over-bound", evaluate(P(10, 500.0, 126.0, True)))

    def test_range_unmeasured(self):
        self.assertIn("range-latency-unmeasured", evaluate(P(10, 500.0, None, True)))

    def test_small_purejs_ok(self):
        self.assertEqual(evaluate(P(1024**2, 50.0, 50.0, False)), [])

    def test_zero(self):
        self.assertIn("throughput-unmeasured", evaluate(P(10, 0.0, 50.0, True)))


if __name__ == "__main__":
    unittest.main()
