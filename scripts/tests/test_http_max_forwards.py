"""HTTP Max-Forwards method-scoping tests (#25663)."""
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "http_max_forwards.py"
spec = importlib.util.spec_from_file_location("http_max_forwards", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class MaxForwardsTest(unittest.TestCase):
    def test_trace_zero_terminates(self):
        self.assertEqual(mod.proxy_hop("TRACE", ["0"]).action, "terminate")

    def test_options_decrements(self):
        decision = mod.proxy_hop("OPTIONS", ["3"])
        self.assertEqual((decision.action, decision.forwarded_value),
                         ("forward", 2))

    def test_get_zero_ignored(self):
        decision = mod.proxy_hop("GET", ["0"])
        self.assertEqual(decision.action, "forward")
        self.assertIsNone(decision.forwarded_value)

    def test_post_ignored_even_when_junk(self):
        self.assertEqual(mod.proxy_hop("POST", ["junk"]).action, "forward")

    def test_absent_field_forwards(self):
        self.assertEqual(mod.proxy_hop("TRACE", None).action, "forward")

    def test_chain_terminates_at_zero(self):
        chain = mod.simulate_chain("TRACE", 2, proxies=5)
        self.assertEqual([d.action for d in chain],
                         ["forward", "forward", "terminate"])

    def test_conflicting_duplicates_rejected(self):
        self.assertEqual(mod.proxy_hop("TRACE", ["1", "2"]).action, "reject")

    def test_negative_rejected_on_scoped_method(self):
        self.assertEqual(mod.proxy_hop("OPTIONS", ["-1"]).action, "reject")


if __name__ == "__main__":
    unittest.main()
