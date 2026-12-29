import sys, os, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import pm_push_writeback_guard as M


class T(unittest.TestCase):
    def test_ok(self):
        r = M.validate(
            {
                "source": "broker",
                "authenticated": True,
                "idempotency_key": "k",
                "applied": True,
                "broker_ack": True,
            }
        )
        self.assertEqual(r, [])

    def test_source(self):
        r = M.validate(
            {"source": "phone-cache", "authenticated": True, "idempotency_key": "k"}
        )
        self.assertTrue(any(x.startswith("not-broker-sourced") for x in r), r)

    def test_auth(self):
        r = M.validate({"source": "broker", "idempotency_key": "k"})
        self.assertTrue(any(x.startswith("unauthenticated-tap") for x in r), r)

    def test_double(self):
        r = M.validate(
            {
                "source": "broker",
                "authenticated": True,
                "idempotency_key": "k",
                "already_applied": True,
                "apply_again": True,
            }
        )
        self.assertTrue(any(x.startswith("double-apply") for x in r), r)

    def test_expired(self):
        r = M.validate(
            {
                "source": "broker",
                "authenticated": True,
                "idempotency_key": "k",
                "decide_expired": True,
            }
        )
        self.assertTrue(any(x.startswith("expired-decide") for x in r), r)

    def test_superseded(self):
        r = M.validate(
            {
                "source": "broker",
                "authenticated": True,
                "idempotency_key": "k",
                "decide_superseded": True,
            }
        )
        self.assertTrue(any(x.startswith("superseded-decide") for x in r), r)

    def test_idem(self):
        r = M.validate({"source": "broker", "authenticated": True})
        self.assertTrue(any(x.startswith("no-idempotency-key") for x in r), r)

    def test_replay(self):
        r = M.validate(
            {
                "source": "broker",
                "authenticated": True,
                "idempotency_key": "k",
                "offline_replay": True,
            }
        )
        self.assertTrue(any(x.startswith("replay-order") for x in r), r)


if __name__ == "__main__":
    unittest.main()
