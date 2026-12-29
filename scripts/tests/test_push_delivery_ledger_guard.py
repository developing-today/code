import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from push_delivery_ledger_guard import evaluate

SUB = [{"endpoint": "e1", "last_seen_at": 100}]


def codes(subs, inc, sends, now=100):
    return {f["code"] for f in evaluate(subs, inc, sends, now)}


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(
            evaluate(
                SUB,
                [{"id": "i1", "created_at": 0, "delivered": True}],
                [{"incident_id": "i1", "endpoint": "e1", "status": "ok"}],
                100,
            ),
            [],
        )

    def test_incident_no_send_aged(self):
        self.assertEqual(
            codes(SUB, [{"id": "i1", "created_at": 0, "delivered": False}], [], 100000),
            {"incident-no-send"},
        )

    def test_incident_young_no_send_ok(self):
        self.assertEqual(
            evaluate(
                SUB, [{"id": "i1", "created_at": 90, "delivered": False}], [], 100
            ),
            [],
        )

    def test_no_subscriptions_pending(self):
        self.assertIn(
            "no-subscriptions-with-pending",
            codes([], [{"id": "i1", "created_at": 0, "delivered": False}], [], 100000),
        )

    def test_send_unknown_endpoint(self):
        self.assertEqual(
            codes(
                SUB,
                [{"id": "i1", "created_at": 0, "delivered": True}],
                [{"incident_id": "i1", "endpoint": "ghost", "status": "ok"}],
            ),
            {"send-to-unknown-endpoint"},
        )

    def test_gone_still_subscribed(self):
        self.assertEqual(
            codes(
                SUB,
                [{"id": "i1", "created_at": 0, "delivered": False}],
                [{"incident_id": "i1", "endpoint": "e1", "status": "gone"}],
            ),
            {"gone-endpoint-still-subscribed"},
        )

    def test_delivered_without_send(self):
        self.assertEqual(
            codes(SUB, [{"id": "i1", "created_at": 0, "delivered": True}], []),
            {"delivered-without-send"},
        )

    def test_stale_subscription_pending(self):
        old = [{"endpoint": "e1", "last_seen_at": 0}]
        self.assertEqual(
            codes(
                old,
                [{"id": "i1", "created_at": 4000000, "delivered": False}],
                [{"incident_id": "i1", "endpoint": "e1", "status": "ok"}],
                4000000,
            ),
            {"stale-subscription"},
        )

    def test_stale_but_nothing_pending_ok(self):
        old = [{"endpoint": "e1", "last_seen_at": 0}]
        self.assertEqual(evaluate(old, [], [], 4000000), [])


if __name__ == "__main__":
    unittest.main()
