import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import otel_sending_queue_batch_check as check  # noqa: E402


def codes(findings):
    return {f.code for f in findings}


def config(processors, exporter):
    return {
        "exporters": {"otlp": exporter},
        "service": {
            "pipelines": {
                "traces": {
                    "receivers": ["otlp"],
                    "processors": processors,
                    "exporters": ["otlp"],
                }
            }
        },
    }


BOUNDED = {
    "sending_queue": {
        "enabled": True,
        "queue_size": 5000,
        "num_consumers": 4,
        "batch": {"min_size": 8192, "max_size": 16384, "flush_timeout": "200ms"},
    }
}


class SendingQueueBatchCheckTest(unittest.TestCase):
    def test_bounded_exporter_batching_alone_passes(self):
        self.assertEqual(check.validate(config([], BOUNDED)), [])

    def test_double_batching_rejected(self):
        findings = check.validate(config(["batch"], BOUNDED))
        self.assertIn("double-batching", codes(findings))

    def test_batch_processor_alone_passes(self):
        exporter = {"sending_queue": {"enabled": True, "queue_size": 1000}}
        self.assertEqual(check.validate(config(["batch"], exporter)), [])

    def test_unbounded_batch_max_warns(self):
        exporter = {
            "sending_queue": {
                "enabled": True,
                "queue_size": 1000,
                "batch": {"min_size": 8192},
            }
        }
        findings = check.validate(config([], exporter))
        self.assertIn("batch-max-unbounded", codes(findings))
        self.assertEqual(check.errors(findings), [])

    def test_legacy_send_batch_max_unbounded_warns(self):
        exporter = {"send_batch_size": 8192}
        self.assertIn(
            "send-batch-max-unbounded", codes(check.validate(config([], exporter)))
        )

    def test_min_exceeds_max_rejected(self):
        exporter = {
            "sending_queue": {
                "enabled": True,
                "queue_size": 1000,
                "batch": {"min_size": 20000, "max_size": 16384},
            }
        }
        self.assertIn(
            "batch-min-exceeds-max", codes(check.validate(config([], exporter)))
        )

    def test_unbounded_queue_and_bad_flush_rejected(self):
        exporter = {
            "sending_queue": {
                "enabled": True,
                "batch": {"max_size": 100, "flush_timeout": "0s"},
            }
        }
        found = codes(check.validate(config([], exporter)))
        self.assertIn("queue-size-unbounded", found)
        self.assertIn("flush-timeout", found)

    def test_batch_on_disabled_queue_warns(self):
        exporter = {"sending_queue": {"enabled": False, "batch": {"max_size": 100}}}
        self.assertIn(
            "batch-on-disabled-queue", codes(check.validate(config([], exporter)))
        )


if __name__ == "__main__":
    unittest.main()
