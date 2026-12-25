import sys, unittest

sys.path.insert(0, "scripts")
from world_graduation_evacuation_guard import Move, validate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate([Move("x")]), [])

    def test_bad_0_graduate_steps(self):
        self.assertTrue(validate([Move("x", graduate_steps=((1, 4),))]))

    def test_bad_1_evacuate_steps(self):
        self.assertTrue(validate([Move("x", evacuate_steps=((4, 1),))]))

    def test_bad_2_signed_journal(self):
        self.assertTrue(validate([Move("x", signed_journal=False)]))

    def test_bad_3_blake3_closure(self):
        self.assertTrue(validate([Move("x", blake3_closure=False)]))

    def test_bad_4_closure_verified(self):
        self.assertTrue(validate([Move("x", closure_verified=False)]))

    def test_bad_5_signed_petname_handoff(self):
        self.assertTrue(validate([Move("x", signed_petname_handoff=False)]))

    def test_bad_6_trusts_old_hub(self):
        self.assertTrue(validate([Move("x", trusts_old_hub=True)]))


if __name__ == "__main__":
    unittest.main()
