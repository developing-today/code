import sys, unittest

sys.path.insert(0, "scripts")
from pm_git_sync_divergence_guard import decide


class T(unittest.TestCase):
    def test_noop(self):
        self.assertEqual(decide(0, 0), ("noop", []))

    def test_ff(self):
        self.assertEqual(decide(0, 5), ("fast-forward", []))

    def test_ahead(self):
        self.assertEqual(decide(3, 0)[0], "alert-ahead-only")

    def test_diverged(self):
        a, f = decide(2, 2)
        self.assertEqual(a, "alert-diverged")
        self.assertTrue(any("diverged" in x for x in f))

    def test_dirty_blocks_ff(self):
        self.assertEqual(decide(0, 1, dirty=True)[0], "refuse")

    def test_held_blocks_ff(self):
        self.assertEqual(decide(0, 1, branch_held_elsewhere=True)[0], "refuse")

    def test_unknown_counts(self):
        self.assertEqual(decide(None, 1)[0], "refuse")

    def test_negative(self):
        self.assertEqual(decide(-1, 0)[0], "refuse")


if __name__ == "__main__":
    unittest.main()
