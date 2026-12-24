import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from rfc8936_poll_delivery import PollReceiver


class T(unittest.TestCase):
    def test_maxevents_zero_final_drain(self):
        r = PollReceiver()
        r.deliver(["a", "b"])
        out = r.poll(0, ack=["a", "b"])
        self.assertTrue(out["final"])
        self.assertFalse(out["want_more"])
        self.assertEqual(out["pending"], [])

    def test_positive_maxevents_wants_more(self):
        r = PollReceiver()
        out = r.poll(10, ack=[])
        self.assertTrue(out["want_more"])
        self.assertFalse(out["final"])

    def test_jti_idempotent_redelivery(self):
        r = PollReceiver()
        r.deliver(["a"])
        r.poll(5, ack=["a"])
        self.assertEqual(r.deliver(["a"]), [])
        self.assertEqual(r.processed, ["a"])

    def test_pending_dupe_not_reprocessed(self):
        r = PollReceiver()
        r.deliver(["a"])
        self.assertEqual(r.deliver(["a"]), [])
        self.assertEqual(r.processed, ["a"])

    def test_seterrs_outside_ack_rejected(self):
        r = PollReceiver()
        r.deliver(["a"])
        with self.assertRaises(ValueError):
            r.poll(5, ack=[], set_errs={"a": "invalid_issuer"})

    def test_seterrs_unknown_code_rejected(self):
        r = PollReceiver()
        r.deliver(["a"])
        with self.assertRaises(ValueError):
            r.poll(5, ack=["a"], set_errs={"a": "bogus"})

    def test_seterrs_valid(self):
        r = PollReceiver()
        r.deliver(["a"])
        out = r.poll(5, ack=["a"], set_errs={"a": "invalid_issuer"})
        self.assertEqual(out["pending"], [])

    def test_negative_maxevents(self):
        with self.assertRaises(ValueError):
            PollReceiver().poll(-1, ack=[])


if __name__ == "__main__":
    unittest.main()
