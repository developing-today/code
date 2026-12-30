"""OTel healthcheck v2 tests (#27163)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "otel_healthcheck_v2.py"
spec = importlib.util.spec_from_file_location("otel_healthcheck_v2", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)

GOOD = {
    "extensions": {
        "healthcheck": {
            "probes": {"liveness": {"path": "/live"}, "readiness": {"path": "/ready"}}
        }
    }
}


class OtelHealthcheckTest(unittest.TestCase):
    def test_migrated_config_clean(self):
        self.assertEqual(mod.check_config(GOOD, [f"+{mod.FEATURE_GATE}"]), [])

    def test_deprecated_key_flagged_nested(self):
        cfg = {
            "extensions": {
                "healthcheck": {
                    "check_collector_pipeline": {"enabled": True},
                    "probes": {"liveness": {}, "readiness": {}},
                }
            }
        }
        probs = mod.check_config(cfg, [f"+{mod.FEATURE_GATE}"])
        self.assertTrue(any("deprecated" in p for p in probs))

    def test_gate_missing_and_disabled(self):
        self.assertTrue(mod.check_config(GOOD, []))
        probs = mod.check_config(GOOD, [f"-{mod.FEATURE_GATE}"])
        self.assertTrue(any("disabled" in p for p in probs))

    def test_missing_probes(self):
        cfg = {"extensions": {"healthcheck": {}}}
        probs = mod.check_config(cfg, [f"+{mod.FEATURE_GATE}"])
        self.assertEqual(len(probs), 2)

    def test_recoverable_fails_readiness_only(self):
        self.assertEqual(
            mod.probe_outcome("error", "recoverable"),
            {"liveness": True, "readiness": False},
        )

    def test_permanent_fails_both(self):
        self.assertEqual(
            mod.probe_outcome("error", "permanent"),
            {"liveness": False, "readiness": False},
        )

    def test_aggregate_worst_of(self):
        out = mod.aggregate([("ok", None), ("error", "recoverable")])
        self.assertEqual(out, {"liveness": True, "readiness": False})
        out = mod.aggregate([("error", "recoverable"), ("error", "permanent")])
        self.assertEqual(out, {"liveness": False, "readiness": False})


if __name__ == "__main__":
    unittest.main()
