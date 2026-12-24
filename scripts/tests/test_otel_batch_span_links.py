import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from otel_batch_span_links import (  # noqa: E402
    audit_consumer_config,
    build_batch_span,
)


def msg(t, s):
    return {"context": {"trace_id": t * 32, "span_id": s * 16}}


class TestBatchSpanLinks(unittest.TestCase):
    def test_one_link_per_message(self):
        span = build_batch_span([msg("a", "b"), msg("c", "d")])
        self.assertEqual(len(span["links"]), 2)
        self.assertIsNone(span["parent"])

    def test_invalid_counted_not_dropped_silently(self):
        span = build_batch_span([msg("a", "b"), {"context": None}, msg("0", "b")])
        self.assertEqual(len(span["links"]), 1)
        self.assertEqual(span["invalid_contexts"], 2)

    def test_duplicates_counted(self):
        span = build_batch_span([msg("a", "b"), msg("a", "b")])
        self.assertEqual(len(span["links"]), 1)
        self.assertEqual(span["duplicate_contexts"], 1)

    def test_truncation_counted(self):
        msgs = [msg(format(i, "x"), "b") for i in range(1, 10)]
        span = build_batch_span(msgs, max_links=3)
        self.assertEqual(len(span["links"]), 3)
        self.assertEqual(span["truncated_links"], 6)

    def test_attributes_carried(self):
        m = msg("a", "b")
        m["attributes"] = {"messaging.system": "kafka"}
        span = build_batch_span([m])
        self.assertEqual(span["links"][0]["attributes"], {"messaging.system": "kafka"})

    def test_bad_max_links(self):
        with self.assertRaises(ValueError):
            build_batch_span([], max_links=0)

    def test_audit_flags_parent_only(self):
        findings = audit_consumer_config(
            {"batch_size": 10, "span_links": False, "parent_from_first_message": True}
        )
        self.assertGreaterEqual(len(findings), 2)

    def test_audit_clean(self):
        self.assertEqual(
            audit_consumer_config(
                {
                    "batch_size": 10,
                    "span_links": True,
                    "count_dropped_contexts": True,
                    "count_truncated_links": True,
                }
            ),
            [],
        )

    def test_audit_truncation_accounting(self):
        findings = audit_consumer_config(
            {
                "batch_size": 500,
                "span_links": True,
                "count_dropped_contexts": True,
                "max_links": 128,
            }
        )
        self.assertEqual(len(findings), 1)


if __name__ == "__main__":
    unittest.main()
