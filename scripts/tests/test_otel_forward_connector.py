import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from otel_forward_connector import topology_edges, validate_config


def config(pipelines, connectors=None):
    cfg = {"service": {"pipelines": pipelines}}
    if connectors is not None:
        cfg["connectors"] = connectors
    return cfg


class ForwardConnectorTest(unittest.TestCase):
    def test_zero_config_forms_all_accepted(self):
        pipelines = {
            "traces/in": {"receivers": ["otlp"], "exporters": ["forward"]},
            "traces/out": {"receivers": ["forward"], "exporters": ["otlp"]},
        }
        for connectors in (None, {"forward": None}, {"forward": {}}):
            errors, _ = validate_config(config(pipelines, connectors))
            self.assertEqual([], errors, connectors)

    def test_config_keys_rejected(self):
        pipelines = {
            "traces": {"receivers": ["forward"], "exporters": ["forward/x"]},
            "traces/b": {"receivers": ["forward/x"], "exporters": ["otlp"]},
        }
        errors, _ = validate_config(
            config(pipelines, {"forward/x": {"timeout": "1s"}}))
        self.assertTrue(any("zero-configuration" in e for e in errors))

    def test_fan_in_and_fan_out_same_signal(self):
        pipelines = {
            "logs/a": {"receivers": ["filelog"], "exporters": ["forward"]},
            "logs/b": {"receivers": ["otlp"], "exporters": ["forward"]},
            "logs/out1": {"receivers": ["forward"], "exporters": ["otlp"]},
            "logs/out2": {"receivers": ["forward"], "exporters": ["debug"]},
        }
        cfg = config(pipelines)
        errors, _ = validate_config(cfg)
        self.assertEqual([], errors)
        self.assertEqual(4, len(topology_edges(cfg)))

    def test_signal_change_rejected(self):
        pipelines = {
            "traces": {"receivers": ["otlp"], "exporters": ["forward"]},
            "metrics": {"receivers": ["forward"], "exporters": ["otlp"]},
        }
        errors, _ = validate_config(config(pipelines))
        self.assertTrue(any("change signal" in e for e in errors))

    def test_dangling_ends_rejected(self):
        only_exporter = {"traces": {"receivers": ["otlp"],
                                    "exporters": ["forward"]}}
        errors, _ = validate_config(config(only_exporter))
        self.assertTrue(any("dropped" in e for e in errors))
        only_receiver = {"traces": {"receivers": ["forward"],
                                    "exporters": ["otlp"]}}
        errors, _ = validate_config(config(only_receiver))
        self.assertTrue(any("no source" in e for e in errors))

    def test_self_loop_and_cycle_rejected(self):
        loop = {"traces": {"receivers": ["forward"], "exporters": ["forward"]}}
        errors, _ = validate_config(config(loop))
        self.assertTrue(any("self-loop" in e for e in errors))
        cycle = {
            "traces/a": {"receivers": ["forward/b"], "exporters": ["forward/a"]},
            "traces/b": {"receivers": ["forward/a"], "exporters": ["forward/b"]},
        }
        errors, _ = validate_config(config(cycle))
        self.assertTrue(any("cycle" in e for e in errors))


if __name__ == "__main__":
    unittest.main()
