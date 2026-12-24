import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pg_wait_event_guard import Role, validate

class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([Role("app"), Role("worker")]), [])
    def test_unset_timeout_refused(self):
        self.assertTrue(validate([Role(
            "app", idle_in_transaction_timeout_s=None)]))
    def test_zero_timeout_refused(self):
        self.assertTrue(validate([Role(
            "app", idle_in_transaction_timeout_s=0)]))
    def test_timeout_bound(self):
        self.assertTrue(validate([Role(
            "app", idle_in_transaction_timeout_s=86400)]))
        self.assertEqual(validate([Role(
            "app", idle_in_transaction_timeout_s=3600)]), [])
    def test_wait_event_required(self):
        self.assertTrue(validate([Role(
            "app", monitoring_uses_wait_event=False)]))
    def test_legacy_waiting_refused(self):
        self.assertTrue(validate([Role(
            "app", monitoring_uses_legacy_waiting=True)]))
    def test_alert_coverage(self):
        self.assertTrue(validate([Role(
            "app", alert_wait_types=("Lock",))]))
    def test_sampling_bound(self):
        self.assertTrue(validate([Role("app", sample_interval_s=300)]))
        self.assertTrue(validate([Role("app", sample_interval_s=0)]))
if __name__ == "__main__":
    unittest.main()
