import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_otlphttp_migration_audit import audit_config, audit_text

GOOD = {
    "encoding": "proto",
    "compression": "gzip",
    "sending_queue": {"enabled": True, "num_consumers": 4, "queue_size": 1000},
}


class T(unittest.TestCase):
    def test_good_config(self):
        cfg = {
            "exporters": {"otlp_http": GOOD},
            "service": {"pipelines": {"traces": {"exporters": ["otlp_http"]}}},
        }
        self.assertEqual(audit_config(cfg), [])

    def test_deprecated_alias_flagged(self):
        e = audit_config({"exporters": {"otlphttp": GOOD}})
        self.assertTrue(any("deprecated" in x for x in e))

    def test_named_alias_flagged(self):
        e = audit_config({"exporters": {"otlphttp/traces": GOOD}})
        self.assertTrue(any("otlp_http" in x for x in e))

    def test_pipeline_reference_flagged(self):
        cfg = {
            "exporters": {"otlp_http": GOOD},
            "service": {"pipelines": {"logs": {"exporters": ["otlphttp"]}}},
        }
        self.assertTrue(any("pipeline" in x for x in audit_config(cfg)))

    def test_encoding_and_compression_required(self):
        e = audit_config(
            {"exporters": {"otlp_http": {"sending_queue": GOOD["sending_queue"]}}}
        )
        joined = " ".join(e)
        self.assertIn("encoding", joined)
        self.assertIn("compression", joined)

    def test_bad_encoding_rejected(self):
        bad = dict(GOOD, encoding="xml")
        self.assertTrue(audit_config({"exporters": {"otlp_http": bad}}))

    def test_queue_bounds_required(self):
        bad = dict(GOOD, sending_queue={"enabled": True})
        e = audit_config({"exporters": {"otlp_http": bad}})
        self.assertTrue(any("num_consumers" in x for x in e))
        self.assertTrue(any("queue_size" in x for x in e))

    def test_queue_unbounded_rejected(self):
        bad = dict(
            GOOD,
            sending_queue={"enabled": False, "num_consumers": 0, "queue_size": 10**9},
        )
        self.assertEqual(len(audit_config({"exporters": {"otlp_http": bad}})), 3)

    def test_text_audit_ignores_current_name(self):
        self.assertEqual(audit_text("otlp_http:\n  endpoint: x\n"), [])
        self.assertTrue(audit_text("otlphttp:\n"))


if __name__ == "__main__":
    unittest.main()
