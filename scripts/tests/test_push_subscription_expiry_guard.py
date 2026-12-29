import sys, unittest

sys.path.insert(0, "scripts")
import push_subscription_expiry_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate(g.GOOD), [])

    def test_empty(self):
        self.assertEqual(
            g.validate({"now_epoch": 1, "subscriptions": []}),
            ["no-subscriptions-recorded"],
        )

    def test_expired_active(self):
        self.assertEqual(
            g.validate(
                {
                    "now_epoch": 300,
                    "subscriptions": [
                        {"endpoint_id": "a", "expires_epoch": 200, "state": "active"}
                    ],
                }
            ),
            ["expired-subscription-still-active"],
        )

    def test_expiry_unknown(self):
        self.assertEqual(
            g.validate(
                {
                    "now_epoch": 1,
                    "subscriptions": [{"endpoint_id": "a", "state": "active"}],
                }
            ),
            ["expiry-unknown"],
        )

    def test_dup(self):
        self.assertEqual(
            g.validate(
                {
                    "now_epoch": 1,
                    "subscriptions": [
                        {"endpoint_id": "a", "expires_epoch": 9},
                        {"endpoint_id": "a", "expires_epoch": 9},
                    ],
                }
            ),
            ["duplicate-endpoint"],
        )

    def test_gone_not_pruned(self):
        self.assertEqual(
            g.validate(
                {
                    "now_epoch": 1,
                    "subscriptions": [
                        {"endpoint_id": "a", "expires_epoch": 9, "state": "gone"}
                    ],
                }
            ),
            ["gone-subscription-not-pruned"],
        )

    def test_rotation(self):
        self.assertEqual(
            g.validate(
                {
                    "now_epoch": 1,
                    "subscriptions": [
                        {"endpoint_id": "a", "expires_epoch": 9, "rotated": True}
                    ],
                }
            ),
            ["rotation-old-endpoint-not-retired"],
        )

    def test_dark(self):
        self.assertEqual(
            g.validate(
                {
                    "now_epoch": 1,
                    "subscriptions": [{"endpoint_id": "a", "expires_epoch": 9}],
                    "registry_empty": True,
                }
            ),
            ["empty-registry-no-alert"],
        )


if __name__ == "__main__":
    unittest.main()
