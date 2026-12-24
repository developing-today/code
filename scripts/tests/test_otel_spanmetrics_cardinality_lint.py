import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import otel_spanmetrics_cardinality_lint as lint  # noqa: E402


def config(connector, traces_processors=("batch",)):
    return {
        "connectors": {"spanmetrics": connector},
        "service": {
            "pipelines": {
                "traces": {
                    "receivers": ["otlp"],
                    "processors": list(traces_processors),
                    "exporters": ["spanmetrics"],
                },
                "metrics": {"receivers": ["spanmetrics"], "exporters": ["prometheus"]},
            }
        },
    }


def codes(findings):
    return {f.code for f in findings}


class SpanmetricsLintTest(unittest.TestCase):
    def test_bounded_custom_dimensions_pass(self):
        findings = lint.validate(
            config(
                {
                    "dimensions": [{"name": "http.method"}],
                    "aggregation_cardinality_limit": 1000,
                }
            )
        )
        self.assertEqual(lint.errors(findings), [])

    def test_unbounded_custom_dimensions_error(self):
        findings = lint.validate(config({"dimensions": [{"name": "http.route"}]}))
        self.assertIn("unbounded-custom-dimensions", codes(findings))

    def test_exclude_dimensions_bounds(self):
        findings = lint.validate(
            config(
                {
                    "dimensions": [{"name": "http.route"}],
                    "exclude_dimensions": ["http.route.id"],
                }
            )
        )
        self.assertEqual(lint.errors(findings), [])

    def test_included_and_excluded_overlap(self):
        findings = lint.validate(
            config(
                {
                    "dimensions": [{"name": "http.route"}],
                    "exclude_dimensions": ["http.route"],
                    "aggregation_cardinality_limit": 10,
                }
            )
        )
        self.assertIn("dimension-included-and-excluded", codes(findings))

    def test_bad_and_huge_limits(self):
        for bad in (0, -1, "100", True):
            findings = lint.validate(
                config(
                    {
                        "dimensions": [{"name": "a.b"}],
                        "aggregation_cardinality_limit": bad,
                    }
                )
            )
            self.assertIn("bad-cardinality-limit", codes(findings), bad)
            # A bad limit does not count as a bound.
            self.assertIn("unbounded-custom-dimensions", codes(findings), bad)
        findings = lint.validate(
            config(
                {
                    "dimensions": [{"name": "a.b"}],
                    "aggregation_cardinality_limit": 10**9,
                }
            )
        )
        self.assertIn("cardinality-limit-huge", codes(findings))
        self.assertEqual(lint.errors(findings), [])

    def test_self_time_needs_groupbytrace(self):
        findings = lint.validate(config({"self_time": True}))
        self.assertIn("self-time-without-groupbytrace", codes(findings))
        findings = lint.validate(
            config({"self_time": True}, traces_processors=("groupbytrace", "batch"))
        )
        self.assertEqual(lint.errors(findings), [])

    def test_unwired_connector_and_bad_buckets(self):
        cfg = config({"histogram": {"explicit": {"buckets": [10, 5, 5]}}})
        cfg["service"]["pipelines"] = {}
        findings = lint.validate(cfg)
        self.assertIn("connector-not-fed", codes(findings))
        self.assertIn("connector-not-drained", codes(findings))
        self.assertIn("bad-histogram-buckets", codes(findings))

    def test_duplicate_and_default_dimensions(self):
        findings = lint.validate(
            config(
                {
                    "dimensions": [
                        {"name": "service.name"},
                        {"name": "a.b"},
                        {"name": "a.b"},
                        {},
                    ],
                    "aggregation_cardinality_limit": 5,
                }
            )
        )
        self.assertIn("duplicate-dimension", codes(findings))
        self.assertIn("dimension-without-name", codes(findings))
        self.assertIn("default-dimension-relisted", codes(findings))


if __name__ == "__main__":
    unittest.main()
