import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from server_key_pin import PinStore, fingerprint  # noqa: E402


class ServerKeyPinTest(unittest.TestCase):
    def test_first_contact_pins(self):
        store = PinStore()
        status, fp = store.contact("relay", b"key-a", now=100)
        self.assertEqual(status, "pinned")
        self.assertEqual(fp, fingerprint(b"key-a"))

    def test_same_key_matches(self):
        store = PinStore()
        store.contact("relay", b"key-a", now=100)
        self.assertEqual(store.contact("relay", b"key-a", now=200)[0],
                         "match")

    def test_mismatch_refused_and_named(self):
        store = PinStore()
        store.contact("relay", b"key-a", now=100)
        status, detail = store.contact("relay", b"key-b", now=200)
        self.assertEqual(status, "mismatch")
        self.assertIn("relay", detail)
        # Pin unchanged: original key still matches.
        self.assertEqual(store.contact("relay", b"key-a", now=300)[0],
                         "match")

    def test_rotation_requires_signature_or_reason(self):
        store = PinStore()
        store.contact("relay", b"key-a", now=100)
        ok, _ = store.rotate("relay", b"key-b", now=200)
        self.assertFalse(ok)
        ok, _ = store.rotate("relay", b"key-b", now=200,
                             signed_by_old=True)
        self.assertTrue(ok)
        self.assertEqual(store.contact("relay", b"key-b", now=300)[0],
                         "match")

    def test_operator_repin_records_reason(self):
        store = PinStore()
        store.contact("relay", b"key-a", now=100)
        ok, _ = store.rotate("relay", b"key-b", now=200,
                             operator_reason="host rebuilt, verified OOB")
        self.assertTrue(ok)
        rotation = [h for h in store.history if h["event"] == "rotated"]
        self.assertEqual(rotation[0]["operator_reason"],
                         "host rebuilt, verified OOB")

    def test_rotate_without_pin_refused(self):
        store = PinStore()
        self.assertFalse(store.rotate("nope", b"k", now=0,
                                      signed_by_old=True)[0])

    def test_stale_pin_reported_not_dropped(self):
        store = PinStore(stale_after=100)
        store.contact("relay", b"key-a", now=0)
        self.assertEqual(store.stale_pins(now=101), ["relay"])
        # Still pinned: a different key is still a mismatch.
        self.assertEqual(store.contact("relay", b"key-b", now=102)[0],
                         "mismatch")

    def test_fingerprint_stable_and_distinct(self):
        self.assertEqual(fingerprint(b"a"), fingerprint(b"a"))
        self.assertNotEqual(fingerprint(b"a"), fingerprint(b"b"))
        with self.assertRaises(ValueError):
            fingerprint(b"")


if __name__ == "__main__":
    unittest.main()
