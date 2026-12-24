"""RFC 9539 unilateral probing tests (#27092)."""
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc9539_unilateral_probe.py"
spec = importlib.util.spec_from_file_location("rfc9539_unilateral_probe", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class ProbeTest(unittest.TestCase):
    def test_initial_probe_port853_alpn(self):
        d = mod.UnilateralProbe().decide("ns.example", 0, True)
        self.assertEqual((d["action"], d["port"], d["alpn"]),
                         ("probe", 853, "dot"))
        self.assertEqual(d["fallback_alpn"], "doq")

    def test_connectivity_gate_defers_without_leak(self):
        d = mod.UnilateralProbe().decide("ns.example", 0, False)
        self.assertEqual(d["action"], "defer")
        self.assertEqual(d["transport"], "do53")

    def test_success_remembered(self):
        p = mod.UnilateralProbe()
        p.record("ns.example", 0, "success", "doq")
        d = p.decide("ns.example", 100, True)
        self.assertEqual((d["action"], d["transport"], d["alpn"]),
                         ("use", "doq", "doq"))

    def test_failure_falls_back_do53_and_caches(self):
        p = mod.UnilateralProbe()
        out = p.record("ns.example", 0, "session-failure")
        self.assertTrue(out["fallback"])
        self.assertEqual(p.decide("ns.example", 100, True)["transport"],
                         "do53")

    def test_negative_ttl_expiry_reprobes(self):
        p = mod.UnilateralProbe(negative_ttl=10)
        p.record("ns.example", 0, "timeout")
        self.assertEqual(p.decide("ns.example", 11, True)["action"], "probe")

    def test_bad_outcome_rejected(self):
        with self.assertRaises(ValueError):
            mod.UnilateralProbe().record("ns.example", 0, "bogus")


if __name__ == "__main__":
    unittest.main()
