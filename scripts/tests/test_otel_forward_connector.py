"""OTel forwardconnector topology tests (#27143)."""
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "otel_forward_connector.py"
spec = importlib.util.spec_from_file_location("otel_forward_connector", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


def pipe(signal, receivers=(), exporters=()):
    return {"signal": signal, "receivers": list(receivers),
            "exporters": list(exporters)}


class ForwardConnectorTest(unittest.TestCase):
    def test_fan_out_zero_config_accepted(self):
        pipelines = {
            "traces/in": pipe("traces", ["otlp"], ["forward"]),
            "traces/a": pipe("traces", ["forward"], ["jaeger"]),
            "traces/b": pipe("traces", ["forward"], ["zipkin"]),
        }
        # No connectors entry at all: missing config is not flagged.
        self.assertEqual(mod.validate_topology(pipelines, {}), [])
        self.assertEqual(
            mod.validate_topology(pipelines, {"forward": None}), [])

    def test_fan_in_accepted(self):
        pipelines = {
            "metrics/a": pipe("metrics", ["prometheus"], ["forward"]),
            "metrics/b": pipe("metrics", ["hostmetrics"], ["forward"]),
            "metrics/out": pipe("metrics", ["forward"], ["otlp"]),
        }
        self.assertEqual(mod.validate_topology(pipelines, {}), [])

    def test_config_block_rejected(self):
        pipelines = {
            "logs/in": pipe("logs", ["filelog"], ["forward"]),
            "logs/out": pipe("logs", ["forward"], ["otlp"]),
        }
        violations = mod.validate_topology(
            pipelines, {"forward": {"timeout": "5s"}})
        self.assertTrue(any("zero-configuration" in v for v in violations))

    def test_cross_signal_rejected(self):
        pipelines = {
            "traces/in": pipe("traces", ["otlp"], ["forward"]),
            "metrics/out": pipe("metrics", ["forward"], ["otlp"]),
        }
        violations = mod.validate_topology(pipelines, {})
        self.assertTrue(any("same-signal" in v for v in violations))

    def test_dangling_forward_rejected(self):
        pipelines = {"traces/in": pipe("traces", ["otlp"], ["forward"])}
        violations = mod.validate_topology(pipelines, {})
        self.assertTrue(any("exporter in one pipeline" in v
                            for v in violations))

    def test_cycle_rejected(self):
        pipelines = {
            "traces/a": pipe("traces", ["forward/2"], ["forward"]),
            "traces/b": pipe("traces", ["forward"], ["forward/2"]),
        }
        violations = mod.validate_topology(pipelines, {})
        self.assertTrue(any("cycle" in v for v in violations))


if __name__ == "__main__":
    unittest.main()
