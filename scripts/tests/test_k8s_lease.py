"""coordination.k8s.io/v1 Lease tests (#27151)."""
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "k8s_lease.py"
spec = importlib.util.spec_from_file_location("k8s_lease", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class LeaseTest(unittest.TestCase):
    def test_expiry_is_renew_plus_duration(self):
        lease = mod.Lease(holder="a", duration_seconds=15, renew_time=100.0)
        self.assertFalse(mod.is_expired(lease, 114.9))
        self.assertTrue(mod.is_expired(lease, 115.0))

    def test_no_renew_time_never_proves_liveness(self):
        lease = mod.Lease(holder="a", renew_time=None)
        self.assertTrue(mod.is_expired(lease, 0.0))
        self.assertTrue(mod.heartbeat_stale(lease, 0.0, max_age_seconds=10))

    def test_acquire_rules_and_takeover_transition(self):
        lease = mod.Lease(holder="a", duration_seconds=15,
                          acquire_time=90.0, renew_time=100.0)
        self.assertIsNone(mod.acquire(lease, "b", 110.0))
        taken = mod.acquire(lease, "b", 116.0)
        self.assertEqual(taken.holder, "b")
        self.assertEqual(taken.transitions, 1)
        self.assertEqual(taken.acquire_time, 116.0)
        renewed = mod.acquire(lease, "a", 110.0)
        self.assertEqual(renewed.transitions, 0)
        self.assertEqual(renewed.acquire_time, 90.0)

    def test_release_on_exit_only_by_holder(self):
        lease = mod.Lease(holder="a", duration_seconds=15, renew_time=100.0)
        released = mod.release_on_exit(lease, "a")
        self.assertEqual(released.holder, "")
        self.assertEqual(released.duration_seconds, 1)
        self.assertIsNone(mod.release_on_exit(lease, "b"))
        self.assertTrue(mod.can_acquire(released, "b", 100.0))

    def test_apiserver_identity_gc_window(self):
        labels = {mod.APISERVER_IDENTITY_LABEL: "apiserver-1"}
        lease = mod.Lease(holder="apiserver-1", renew_time=1000.0,
                          labels=labels)
        self.assertFalse(mod.identity_gc_eligible(lease, 1000.0 + 3600))
        self.assertTrue(mod.identity_gc_eligible(lease, 1000.0 + 3601))
        plain = mod.Lease(holder="x", renew_time=0.0)
        self.assertFalse(mod.identity_gc_eligible(plain, 10**9))


if __name__ == "__main__":
    unittest.main()
