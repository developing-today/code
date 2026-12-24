import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pm_push_unification_guard import (
    delivery_health, on_endpoint_gone, validate_push_topology)

GOOD = {"registries": ["pm-push"], "senders": ["pm-push-sender"],
        "endpoints": {"android": "first-class", "web": "first-class"},
        "response_handling": "central"}

class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_push_topology(GOOD), [])
    def test_two_registries(self):
        f = validate_push_topology({**GOOD, "registries": ["a", "b"]})
        self.assertIn("registry-count-not-one:2", f)
    def test_two_senders(self):
        f = validate_push_topology({**GOOD, "senders": []})
        self.assertIn("sender-count-not-one:0", f)
    def test_android_first_class(self):
        f = validate_push_topology(
            {**GOOD, "endpoints": {"android": "second-class"}})
        self.assertIn("android-not-first-class-endpoint", f)
    def test_central_responses(self):
        f = validate_push_topology({**GOOD, "response_handling": "per-surface"})
        self.assertIn("responses-not-handled-centrally", f)
    def test_dark_zero_subs(self):
        self.assertIn("dark-delivery-zero-subscriptions",
                      delivery_health(0, 2, 0.5))
        self.assertEqual(delivery_health(0, 0, 0.5), [])
    def test_dark_ledger_silent(self):
        self.assertIn("dark-delivery-ledger-silent",
                      delivery_health(5, 2, 8))
        self.assertEqual(delivery_health(5, 2, 1), [])
    def test_gone_prune(self):
        self.assertEqual(on_endpoint_gone(3), "prune")
        self.assertEqual(on_endpoint_gone(1), "prune-and-raise")

if __name__ == "__main__":
    unittest.main()
