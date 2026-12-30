import sys, unittest

sys.path.insert(0, "scripts")
from close_authority_guard import CloseAttempt, decide, claimant_mode

A = lambda **k: CloseAttempt(
    **{
        **dict(
            issue=7610,
            actor_kind="felix-lane",
            trigger="pr-merge",
            pr_text="Fixes #7610",
        ),
        **k,
    }
)


class T(unittest.TestCase):
    def test_explicit_close_allowed(self):
        self.assertEqual(decide(A())[0], "allow")

    def test_refs_only_refused(self):
        self.assertEqual(decide(A(pr_text="Refs #7610"))[0], "refuse")

    def test_wrong_issue_keyword_refused(self):
        self.assertEqual(decide(A(pr_text="Fixes #9999"))[0], "refuse")

    def test_column_move_refused(self):
        self.assertEqual(decide(A(trigger="column-move"))[0], "refuse")

    def test_vendor_refused(self):
        self.assertEqual(decide(A(actor_kind="vendor"))[0], "refuse")

    def test_missing_config_denies(self):
        self.assertEqual(decide(A(config_present=False))[0], "refuse")

    def test_open_subissues_refused(self):
        self.assertEqual(decide(A(open_sub_issues=2))[0], "refuse")

    def test_missing_claimant_mode_finding(self):
        self.assertEqual(claimant_mode(None)[0], "finding")


if __name__ == "__main__":
    unittest.main()
