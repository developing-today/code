import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from push_endpoint_pruning_guard import evaluate

BASE = {
    "endpoint": "https://push.example/a",
    "last_status": 201,
    "transient_retries": 0,
    "backoff_applied": True,
    "vapid_key": "K",
    "age_days": 3,
}


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(evaluate([dict(BASE)], "K"), [])

    def test_gone_still_listed(self):
        s = dict(BASE, last_status=410)
        self.assertTrue(any("410" in f for f in evaluate([s], "K")))

    def test_gone_pruned_ok(self):
        s = dict(BASE, last_status=410, in_send_list=False)
        self.assertEqual(evaluate([s], "K"), [])

    def test_retry_bound(self):
        s = dict(BASE, transient_retries=9)
        self.assertTrue(any("exceed bound" in f for f in evaluate([s], "K")))

    def test_retry_no_backoff(self):
        s = dict(BASE, transient_retries=2, backoff_applied=False)
        self.assertTrue(any("without backoff" in f for f in evaluate([s], "K")))

    def test_vapid_mismatch(self):
        s = dict(BASE, vapid_key="OTHER")
        self.assertTrue(any("VAPID" in f for f in evaluate([s], "K")))

    def test_stale_subscription(self):
        s = dict(BASE, age_days=200)
        self.assertTrue(any("without refresh" in f for f in evaluate([s], "K")))

    def test_stale_but_refreshed(self):
        s = dict(BASE, age_days=200, refreshed=True)
        self.assertEqual(evaluate([s], "K"), [])


if __name__ == "__main__":
    unittest.main()
