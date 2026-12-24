import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from worktree_cleanup_audit import audit, plan_cleanup


class T(unittest.TestCase):
    def test_leaky_flagged(self):
        self.assertTrue(audit('wt=$(mktemp -d)\ngit worktree add "$wt" HEAD\n'))

    def test_trap_exit_clean(self):
        self.assertEqual(
            audit(
                'wt=$(mktemp -d)\ntrap \'rm -rf "$wt"\' EXIT\ngit worktree add "$wt" HEAD\n'
            ),
            [],
        )

    def test_trap_without_exit_flagged(self):
        self.assertTrue(
            audit(
                'wt=$(mktemp -d)\ntrap \'rm -rf "$wt"\' INT\ngit worktree add "$wt" HEAD\n'
            )
        )

    def test_worktree_remove_trap_clean(self):
        self.assertEqual(
            audit(
                'wt=$(mktemp -d)\ntrap \'git worktree remove --force "$wt"\' EXIT\ngit worktree add "$wt" HEAD\n'
            ),
            [],
        )

    def test_no_temp_no_findings(self):
        self.assertEqual(audit("echo hi\n"), [])

    def test_braced_var(self):
        self.assertEqual(
            audit(
                'wt=$(mktemp -d)\ntrap \'rm -rf "${wt}"\' EXIT\ngit worktree add "${wt}" HEAD\n'
            ),
            [],
        )

    def test_plan_cleanup(self):
        self.assertIn("EXIT", plan_cleanup("wt"))
        self.assertIn("$wt", plan_cleanup("wt"))


if __name__ == "__main__":
    unittest.main()
