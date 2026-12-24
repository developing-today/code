import sys, pathlib, unittest
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from otel_sumconnector_dimension_check import *

POINTS = [
    {"value": 10, "attributes": {"service": "a", "region": "us", "az": "1"}},
    {"value": 5, "attributes": {"service": "a", "region": "us", "az": "2"}},
    {"value": 7, "attributes": {"service": "a", "region": "eu", "az": "1"}},
    {"value": 3, "attributes": {"service": "b", "region": "us", "az": "1"}},
]

class T(unittest.TestCase):
    def test_two_dimension_aggregation(self):
        out = aggregate(POINTS, ["service", "region"])
        self.assertEqual(out, {("a", "us"): 15, ("a", "eu"): 7,
                               ("b", "us"): 3})

    def test_three_dimensions_no_inflation(self):
        # The #48776 regression: total must not scale with dimension count.
        for dims in (["service"], ["service", "region"],
                     ["service", "region", "az"]):
            out = aggregate(POINTS, dims)
            self.assertEqual(sum(out.values()), 25, dims)
            self.assertEqual(check_no_inflation(POINTS, dims), [])

    def test_missing_dimension_grouped_not_dropped(self):
        points = POINTS + [{"value": 2, "attributes": {"service": "a"}}]
        out = aggregate(points, ["service", "region"])
        self.assertEqual(out[("a", None)], 2)
        self.assertEqual(sum(out.values()), 27)

    def test_duplicate_or_empty_dimensions_rejected(self):
        with self.assertRaises(ValueError):
            aggregate(POINTS, [])
        with self.assertRaises(ValueError):
            aggregate(POINTS, ["service", "service"])

    def test_delta_to_cumulative(self):
        self.assertEqual(convert_temporality([10, 5, 7], "delta",
                                             "cumulative"), [10, 15, 22])
        self.assertEqual(convert_temporality([5], "delta", "cumulative",
                                             previous=100), [105])

    def test_cumulative_to_delta_with_reset(self):
        self.assertEqual(convert_temporality([10, 15, 3, 9], "cumulative",
                                             "delta"), [10, 5, 3, 6])

    def test_pipeline_order_prometheus(self):
        good = ["receiver", "sumconnector", "deltatocumulative", "debug"]
        self.assertEqual(validate_pipeline(good), [])
        bad = ["receiver", "deltatocumulative", "sumconnector"]
        self.assertTrue(any("double-counts" in e
                            for e in validate_pipeline(bad)))
        missing = ["receiver", "sumconnector"]
        self.assertTrue(validate_pipeline(missing))

    def test_debug_before_connector_flagged(self):
        stages = ["receiver", "debug", "sumconnector", "deltatocumulative"]
        self.assertTrue(any("debug" in e for e in validate_pipeline(stages)))

    def test_audit_combines(self):
        stages = ["receiver", "sumconnector", "deltatocumulative", "debug"]
        self.assertEqual(audit(POINTS, ["service", "region"], stages), [])

if __name__ == "__main__":
    unittest.main()
