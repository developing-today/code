import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import keri_prerotation as kp  # noqa: E402


class KeriPrerotationTest(unittest.TestCase):
    def test_inception_commits_to_successor(self):
        s0 = kp.incept("id:demo", b"key-a", b"key-b")
        self.assertEqual(s0.sequence, 0)
        self.assertEqual(s0.next_digest, kp.key_digest(b"key-b"))
        self.assertNotEqual(s0.current_digest, s0.next_digest)

    def test_inception_refuses_same_key_and_no_identity(self):
        with self.assertRaises(kp.KeriError):
            kp.incept("id:demo", b"key-a", b"key-a")
        with self.assertRaises(kp.KeriError):
            kp.incept("", b"key-a", b"key-b")

    def test_rotation_against_commitment(self):
        s0 = kp.incept("id:demo", b"key-a", b"key-b")
        s1 = kp.rotate(s0, b"key-b", b"key-c")
        self.assertEqual((s1.sequence, s1.identity_id), (1, "id:demo"))
        self.assertEqual(s1.current_digest, s0.next_digest)

    def test_stolen_active_key_cannot_rotate_elsewhere(self):
        s0 = kp.incept("id:demo", b"key-a", b"key-b")
        with self.assertRaises(kp.KeriError):
            kp.rotate(s0, b"attacker-key", b"key-c")

    def test_verify_chain_gap_and_identity_change_refused(self):
        s0 = kp.incept("id:demo", b"key-a", b"key-b")
        s1 = kp.rotate(s0, b"key-b", b"key-c")
        self.assertIs(kp.verify_chain([s0, s1]), s1)
        gap = kp.KeyState("id:demo", 2, s1.next_digest, kp.key_digest(b"d"))
        with self.assertRaises(kp.KeriError):
            kp.verify_chain([s0, gap])
        other = kp.KeyState("id:other", 1, s0.next_digest, kp.key_digest(b"key-c"))
        with self.assertRaises(kp.KeriError):
            kp.verify_chain([s0, other])

    def test_threshold_shares_accepted_sorted(self):
        self.assertEqual(
            kp.check_threshold([(3, b"c"), (1, b"a")], threshold=2, total=3), (1, 3)
        )

    def test_threshold_duplicates_short_and_out_of_range_refused(self):
        for shares in (
            [(1, b"a"), (1, b"b")],
            [(1, b"a")],
            [(4, b"d"), (1, b"a")],
            [(1, b""), (2, b"b")],
        ):
            with self.assertRaises(kp.KeriError):
                kp.check_threshold(shares, threshold=2, total=3)
        with self.assertRaises(kp.KeriError):
            kp.check_threshold([(1, b"a")], threshold=4, total=3)


if __name__ == "__main__":
    unittest.main()
