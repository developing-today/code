import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from lease_fencing_outbox import ClaimStore, LeaseError


class LeaseFencingOutboxTest(unittest.TestCase):
    def test_second_live_claim_refused(self):
        s = ClaimStore()
        s.claim("i", "a", "s1", now=0, ttl=60)
        with self.assertRaises(LeaseError):
            s.claim("i", "b", "s2", now=10, ttl=60)

    def test_renewal_keeps_fence(self):
        s = ClaimStore()
        a = s.claim("i", "a", "s1", now=0, ttl=60)
        again = s.claim("i", "a", "s1", now=50, ttl=60)
        self.assertEqual(a.fence, again.fence)
        self.assertEqual(again.expires_at, 110)

    def test_takeover_advances_fence_and_stales_old_token(self):
        s = ClaimStore()
        a = s.claim("i", "a", "s1", now=0, ttl=60)
        b = s.claim("i", "b", "s2", now=61, ttl=60)
        self.assertEqual(b.fence, a.fence + 1)
        with self.assertRaises(LeaseError):
            s.authorize(a, now=62)

    def test_expired_lease_cannot_write(self):
        s = ClaimStore()
        a = s.claim("i", "a", "s1", now=0, ttl=60)
        with self.assertRaises(LeaseError):
            s.commit_with_outbox(a, now=60, kind="comment", payload={})

    def test_stale_release_does_not_evict_new_holder(self):
        s = ClaimStore()
        a = s.claim("i", "a", "s1", now=0, ttl=60)
        b = s.claim("i", "b", "s2", now=61, ttl=60)
        s.release(a)
        s.authorize(b, now=62)  # still valid

    def test_outbox_illegal_transition_refused(self):
        s = ClaimStore()
        a = s.claim("i", "a", "s1", now=0, ttl=60)
        op = s.commit_with_outbox(a, now=1, kind="comment", payload={"n": 1})
        with self.assertRaises(LeaseError):
            s.transition(op, "confirmed")  # must go through delivering

    def test_verify_before_retry_never_duplicates(self):
        s = ClaimStore()
        a = s.claim("i", "a", "s1", now=0, ttl=60)
        op = s.commit_with_outbox(a, now=1, kind="comment", payload={"n": 1})
        remote = {}
        s.deliver(op, remote)
        s.deliver(op, remote)
        self.assertEqual(len(remote), 1)
        self.assertEqual(op.state, "confirmed")

    def test_lost_ack_retry_confirms_from_remote(self):
        s = ClaimStore()
        a = s.claim("i", "a", "s1", now=0, ttl=60)
        op = s.commit_with_outbox(a, now=1, kind="merge", payload={"pr": 1})
        remote = {op.op_id: "remote-1"}  # landed, ack lost
        s.transition(op, "delivering")
        s.transition(op, "retryable_failure")
        s.deliver(op, remote)
        self.assertEqual(op.state, "confirmed")
        self.assertEqual(op.remote_id, "remote-1")
        self.assertEqual(len(remote), 1)


if __name__ == "__main__":
    unittest.main()
