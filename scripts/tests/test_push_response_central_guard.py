import sys, unittest

sys.path.insert(0, "scripts")
from push_response_central_guard import check_push, _good


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_push(_good()), [])

    def test_bad_0(self):
        r = _good()
        r["response_handler"] = "per-app"
        self.assertTrue(check_push(r), "not central")

    def test_bad_1(self):
        r = _good()
        r["endpoint_classes"] = ["web"]
        self.assertTrue(check_push(r), "missing class")

    def test_bad_2(self):
        r = _good()
        r["vapid_identities"] = ["v1", "v2"]
        self.assertTrue(check_push(r), "two vapid")

    def test_bad_3(self):
        r = _good()
        r["responses"].append({"dedupe_key": "k1"})
        self.assertTrue(check_push(r), "double response")

    def test_bad_4(self):
        r = _good()
        r["responses"][0].update(subscription_expired=True, pruned=False)
        self.assertTrue(check_push(r), "expired not pruned")

    def test_bad_5(self):
        r = _good()
        r["senders"] = 2
        self.assertTrue(check_push(r), "two senders")

    def test_bad_6(self):
        r = _good()
        r["vapid_identities"] = []
        self.assertTrue(check_push(r), "no vapid")


if __name__ == "__main__":
    unittest.main()
