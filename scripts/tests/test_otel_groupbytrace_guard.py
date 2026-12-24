import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_groupbytrace_guard import (alert_state, check_config,
                                    parse_duration, recommend_emit_mode)


def cfg(**proc):
    base = {"wait_duration": "10s", "num_traces": 10000,
            "emit_mode": "trace"}
    base.update(proc)
    return {"processors": {"groupbytrace": base}}


class GroupByTraceGuardTest(unittest.TestCase):
    def test_good_config_ok(self):
        self.assertTrue(check_config(
            cfg(), tail_sampling_downstream=True)["ok"])

    def test_missing_processor_flagged(self):
        self.assertFalse(check_config({"processors": {}})["ok"])

    def test_wait_bounds(self):
        self.assertFalse(check_config(cfg(wait_duration="100ms"))["ok"])
        self.assertFalse(check_config(cfg(wait_duration="5m"))["ok"])
        self.assertFalse(check_config(cfg(wait_duration=None))["ok"])

    def test_num_traces_must_be_positive_int(self):
        for bad in (None, 0, -1, "100", True):
            self.assertFalse(check_config(cfg(num_traces=bad))["ok"], bad)

    def test_memory_headroom_estimate(self):
        result = check_config(cfg(num_traces=100000),
                              memory_limit_bytes=1024 * 1024)
        self.assertFalse(result["ok"])

    def test_service_emit_with_tail_sampling_flagged(self):
        self.assertFalse(check_config(
            cfg(emit_mode="service"),
            tail_sampling_downstream=True)["ok"])
        self.assertTrue(check_config(cfg(emit_mode="service"))["ok"])

    def test_unknown_emit_mode_flagged(self):
        self.assertFalse(check_config(cfg(emit_mode="span"))["ok"])

    def test_alert_thresholds(self):
        self.assertEqual(alert_state(0, 10, 100)["level"], "ok")
        self.assertEqual(alert_state(0, 80, 100)["level"], "warning")
        self.assertEqual(alert_state(3, 10, 100)["level"], "critical")
        self.assertEqual(alert_state(0, 0, 0)["level"], "critical")

    def test_duration_and_recommendation(self):
        self.assertEqual(parse_duration("1m"), 60.0)
        self.assertEqual(parse_duration("250ms"), 0.25)
        self.assertIsNone(parse_duration("soon"))
        self.assertEqual(recommend_emit_mode(4.0), "service")
        self.assertEqual(recommend_emit_mode(
            4.0, tail_sampling_downstream=True), "trace")
        self.assertEqual(recommend_emit_mode(1.0), "trace")


if __name__ == "__main__":
    unittest.main()
