import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from petname_resolution import Candidate, Pin, resolve, skeleton, skeletons_collide

A = Candidate("up1", "world-a", b"key-a", frozenset({"play", "chat"}))
B = Candidate("up2", "world-b", b"key-b", frozenset({"play", "admin"}))


class PetnameResolutionTests(unittest.TestCase):
    def test_skeleton_folds_lookalikes(self):
        self.assertTrue(skeletons_collide("chess", "сhess"))  # Cyrillic с
        self.assertTrue(skeletons_collide("Chess", "CHESS"))
        self.assertTrue(skeletons_collide("modern", "rnodern"))
        self.assertFalse(skeletons_collide("chess", "checkers"))

    def test_skeleton_strips_ignorables(self):
        self.assertEqual(skeleton("che\u200bss"), skeleton("chess"))

    def test_priority_chain_first_upstream_wins(self):
        res = resolve("chess", [[A], [B]])
        self.assertEqual(res.status, "enter")
        self.assertEqual(res.candidate, A)
        res = resolve("chess", [[], [B]])
        self.assertEqual(res.candidate, B)
        self.assertEqual(resolve("chess", [[], []]).status, "not-found")

    def test_quorum_requires_agreement(self):
        a2 = Candidate("up2", "world-a", b"key-a", frozenset({"play"}))
        res = resolve("chess", [[A], [a2], [B]], quorum=2)
        self.assertEqual(res.status, "enter")
        self.assertEqual(res.candidate.world_id, "world-a")
        self.assertEqual(resolve("chess", [[A], [B]], quorum=2).status, "quorum-unmet")

    def test_target_flip_halts_with_cap_delta(self):
        pin = Pin("chess", "up1", "world-a", b"key-a", frozenset({"play", "chat"}))
        res = resolve("chess", [[B]], pin=pin)
        self.assertEqual(res.status, "halted-target-flip")
        self.assertEqual(res.cap_added, frozenset({"admin"}))
        self.assertEqual(res.cap_removed, frozenset({"chat"}))

    def test_pin_match_enters_and_unpinned_name_unaffected(self):
        pin = Pin("chess", "up1", "world-a", b"key-a", frozenset({"play", "chat"}))
        self.assertEqual(resolve("chess", [[A]], pin=pin).status, "enter")
        self.assertEqual(resolve("checkers", [[B]], pin=pin).status, "enter")

    def test_publisher_key_flip_alone_halts(self):
        pin = Pin("chess", "up1", "world-a", b"key-a", frozenset({"play"}))
        flipped = Candidate("up1", "world-a", b"key-evil", frozenset({"play"}))
        self.assertEqual(resolve("chess", [[flipped]], pin=pin).status,
                         "halted-target-flip")


if __name__ == "__main__":
    unittest.main()
