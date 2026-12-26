import sys, unittest

sys.path.insert(0, "scripts")
from idempotency_receipts import Ledger, digest, receipt_view


class T(unittest.TestCase):
    def test_new_then_replay_same_receipt(self):
        led = Ledger()
        v, r = led.claim("k", {"a": 1}, now=0)
        self.assertEqual(v, "new")
        led.finalise("k", fence=r.fence, result={"id": 7})
        v2, r2 = led.claim("k", {"a": 1}, now=10)
        self.assertEqual(v2, "replay")
        self.assertEqual(r2.result, {"id": 7})

    def test_same_key_different_payload_conflicts(self):
        led = Ledger()
        led.claim("k", {"a": 1}, now=0)
        self.assertEqual(led.claim("k", {"a": 2}, now=1)[0], "conflict")

    def test_in_progress_replay_does_not_double_effect(self):
        led = Ledger()
        led.claim("k", {"a": 1}, now=0)
        self.assertEqual(led.claim("k", {"a": 1}, now=1)[0], "in-progress")

    def test_stale_fence_cannot_finalise(self):
        led = Ledger(ttl_s=100)
        _, r = led.claim("k", {"a": 1}, now=0)
        v, r2 = led.reclaim("k", now=50, stale_after_s=10)
        self.assertEqual(v, "reclaimed")
        self.assertEqual(led.finalise("k", fence=r.fence - 1, result=1)[0], "refused")
        self.assertEqual(led.finalise("k", fence=r2.fence, result=1)[0], "done")

    def test_result_immutable(self):
        led = Ledger()
        _, r = led.claim("k", {}, now=0)
        led.finalise("k", fence=r.fence, result=1)
        v, r2 = led.finalise("k", fence=r.fence, result=2)
        self.assertEqual((v, r2.result), ("replay", 1))

    def test_nested_result_is_detached_from_caller_and_wire_view(self):
        led = Ledger()
        _, r = led.claim("k", {}, now=0)
        submitted = {"effect": {"id": 7}}
        self.assertEqual(led.finalise("k", fence=r.fence, result=submitted)[0], "done")

        submitted["effect"]["id"] = 8
        first_view = receipt_view(r)
        self.assertEqual(first_view["result"], {"effect": {"id": 7}})

        first_view["result"]["effect"]["id"] = 9
        _, replay = led.claim("k", {}, now=1)
        self.assertEqual(receipt_view(replay)["result"], {"effect": {"id": 7}})

    def test_expiry_allows_fresh_claim(self):
        led = Ledger(ttl_s=10)
        led.claim("k", {"a": 1}, now=0)
        self.assertEqual(led.claim("k", {"a": 2}, now=11)[0], "new")

    def test_digest_canonical_and_bad_key(self):
        self.assertEqual(digest({"b": 1, "a": 2}), digest({"a": 2, "b": 1}))
        self.assertEqual(Ledger().claim("", {}, now=0)[0], "conflict")

    def test_receipt_view_stable(self):
        led = Ledger()
        _, r = led.claim("k", {"a": 1}, now=0)
        self.assertEqual(receipt_view(r), receipt_view(r))
        self.assertEqual(
            set(receipt_view(r)), {"key", "digest", "state", "result", "fence"}
        )


if __name__ == "__main__":
    unittest.main()
