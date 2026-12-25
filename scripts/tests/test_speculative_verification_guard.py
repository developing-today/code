import sys, unittest

sys.path.insert(0, "scripts")
from speculative_verification_guard import *

B = binding("abc", "tree1", "tc", ["unit", "lint"])
GOOD = [{"name": "unit", "deterministic": True, "read_only": True, "effects": []}]


class T(unittest.TestCase):
    def test_binding_sorted(self):
        self.assertEqual(B[3], ("lint", "unit"))

    def test_binding_requires_parts(self):
        self.assertRaises(ValueError, binding, "", "t", "tc", ["x"])

    def test_opt_in(self):
        self.assertFalse(may_start(False, GOOD)[0])

    def test_good_start(self):
        self.assertTrue(may_start(True, GOOD)[0])

    def test_nondeterministic(self):
        self.assertFalse(may_start(True, [dict(GOOD[0], deterministic=False)])[0])

    def test_mutating(self):
        self.assertFalse(may_start(True, [dict(GOOD[0], effects=["write"])])[0])

    def test_tree_move_invalidates(self):
        self.assertTrue(is_valid(B, "tree1"))
        self.assertFalse(is_valid(B, "tree2"))

    def test_final_gate(self):
        self.assertFalse(satisfies_final_gate(B, "tree1", False)[0])
        self.assertTrue(satisfies_final_gate(B, "tree1", True)[0])
        self.assertEqual(reuse_decision(B, B)[0], "reuse")


if __name__ == "__main__":
    unittest.main()
