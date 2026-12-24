import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from secrets_plane_delta_guard import (
    SecretsPlaneError, apply_refresh, delta_plan, dual_store_put,
    full_refresh_decision, log_record, peer_sync_decision)

class T(unittest.TestCase):
    def test_delta_fetches_only_changed(self):
        plan = delta_plan(["a", "b", "c"],
                          {"a": 2, "b": 1, "d": 1},
                          {"a": 1, "b": 1, "c": 1})
        self.assertEqual(plan["fetch"], ["a", "d"])
        self.assertEqual(plan["kept"], ["b"])
        self.assertEqual(plan["removed_upstream"], ["c"])
    def test_partial_refresh_never_evicts(self):
        rec = apply_refresh(["a", "b"], ["a"], complete=False)
        self.assertEqual(rec["cache"], ["a", "b"])
        self.assertEqual(rec["evicted"], [])
    def test_complete_refresh_evicts(self):
        rec = apply_refresh(["a", "b"], ["a"], complete=True)
        self.assertEqual(rec["cache"], ["a"])
        self.assertEqual(rec["evicted"], ["b"])
    def test_wait_bound(self):
        over = full_refresh_decision(True, 30, 10)
        self.assertFalse(over["refresh"])
        under = full_refresh_decision(True, 5, 10)
        self.assertEqual(under["mode"], "delta")
        fallback = full_refresh_decision(False, 5, 10)
        self.assertEqual(fallback["mode"], "full-list")
    def test_dual_store_divergence(self):
        self.assertTrue(dual_store_put("x", True, True)["synced"])
        rec = dual_store_put("x", True, False)
        self.assertFalse(rec["synced"])
        self.assertEqual(rec["divergence"],
                         {"a": True, "b": False})
    def test_peer_sync_monotonic(self):
        self.assertTrue(peer_sync_decision(3, 5)["sync"])
        self.assertFalse(peer_sync_decision(5, 5)["sync"])
        self.assertFalse(peer_sync_decision(5, 3)["sync"])
    def test_log_names_only(self):
        self.assertEqual(log_record("api-key", "fetch"),
                         {"secret": "api-key", "action": "fetch"})
        with self.assertRaises(SecretsPlaneError):
            log_record("api-key=hunter2", "fetch")
        with self.assertRaises(SecretsPlaneError):
            log_record("api-key", "print-value")
    def test_malformed_inputs(self):
        with self.assertRaises(SecretsPlaneError):
            delta_plan(["a"], ["not-a-map"], {})
        with self.assertRaises(SecretsPlaneError):
            peer_sync_decision(-1, 2)
        with self.assertRaises(SecretsPlaneError):
            dual_store_put("", True, True)

if __name__ == "__main__":
    unittest.main()
