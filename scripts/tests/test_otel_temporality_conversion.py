import sys, unittest

sys.path.insert(0, "scripts")
from otel_temporality_conversion import DeltaToCumulative, CumulativeToDelta, audit


class T(unittest.TestCase):
    def test_accumulate(self):
        d = DeltaToCumulative(60)
        self.assertEqual(d.add("a", 5, 0), 5)
        self.assertEqual(d.add("a", 7, 10), 12)

    def test_negative_delta(self):
        with self.assertRaises(ValueError):
            DeltaToCumulative(60).add("a", -1, 0)

    def test_eviction(self):
        d = DeltaToCumulative(60)
        d.add("a", 5, 0)
        d.add("b", 1, 1000)
        self.assertEqual(d.series_count(), 1)

    def test_first_point_none(self):
        self.assertIsNone(CumulativeToDelta(60).add("a", 100, 0))

    def test_delta(self):
        c = CumulativeToDelta(60)
        c.add("a", 100, 0)
        self.assertEqual(c.add("a", 130, 10), 30)

    def test_reset(self):
        c = CumulativeToDelta(60)
        c.add("a", 100, 0)
        self.assertEqual(c.add("a", 4, 10), 4)

    def test_audit_missing_staleness(self):
        f = audit({"processors": ["deltatocumulative"]})
        self.assertEqual(f[0][0], "error")

    def test_audit_memory(self):
        f = audit(
            {
                "processors": ["deltatocumulative"],
                "max_staleness_s": 300,
                "expected_series": 10**7,
                "memory_budget_bytes": 1000,
            }
        )
        self.assertTrue(any(s == "error" for s, _ in f))


if __name__ == "__main__":
    unittest.main()
