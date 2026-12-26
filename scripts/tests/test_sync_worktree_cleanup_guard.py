import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from sync_worktree_cleanup_guard import Script, evaluate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(Script(True, True, True, True, True, 0)), [])

    def test_notrap(self):
        self.assertIn(
            "no-cleanup-trap-before-mktemp",
            evaluate(Script(True, False, True, True, True, 0)),
        )

    def test_signals(self):
        self.assertIn(
            "trap-misses-signal-paths",
            evaluate(Script(True, True, False, True, True, 0)),
        )

    def test_registered(self):
        self.assertIn(
            "cleanup-leaves-worktree-registered",
            evaluate(Script(True, True, True, False, True, 0)),
        )

    def test_prune(self):
        self.assertIn(
            "no-worktree-prune-after-remove",
            evaluate(Script(True, True, True, True, False, 0)),
        )

    def test_leak(self):
        self.assertIn(
            "leaked-worktree-bytes-present",
            evaluate(Script(True, True, True, True, True, 10)),
        )

    def test_nocreate(self):
        self.assertEqual(evaluate(Script(False, False, False, False, False, 0)), [])

    def test_allbad(self):
        self.assertEqual(len(evaluate(Script(True, False, False, False, False, 10))), 5)


if __name__ == "__main__":
    unittest.main()
