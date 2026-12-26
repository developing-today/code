import sys, unittest

sys.path.insert(0, "scripts")
from unowned_pr_disposition import (
    PullRequest,
    disposition,
    plan,
    CLOSE,
    ROUTE,
    HOLD_PAIR,
    HOLD_STALE,
)


class T(unittest.TestCase):
    def test_real_current_routes(self):
        self.assertEqual(disposition(PullRequest(1, "code", True, True))[0], ROUTE)

    def test_no_real_changes_closes(self):
        outcome, reason = disposition(PullRequest(2, "code", False, True))
        self.assertEqual(outcome, CLOSE)
        self.assertIn("no real changes", reason)

    def test_stale_holds_for_revalidation(self):
        self.assertEqual(
            disposition(PullRequest(3, "code", True, False))[0], HOLD_STALE
        )

    def test_duplicate_family_holds_until_pairwise(self):
        pr = PullRequest(4, "code", True, True, "fam-a")
        self.assertEqual(disposition(pr)[0], HOLD_PAIR)
        resolved = PullRequest(4, "code", True, True, "fam-a", pair_resolved=True)
        self.assertEqual(disposition(resolved)[0], ROUTE)

    def test_pair_hold_beats_close(self):
        pr = PullRequest(5, "code", False, True, "fam-a")
        self.assertEqual(disposition(pr)[0], HOLD_PAIR)

    def test_plan_groups_and_unresolved(self):
        prs = [
            PullRequest(1, "code", True, True),
            PullRequest(2, "code", False, True),
            PullRequest(4, "code", True, True, "fam-a"),
            PullRequest(5, "code", True, True, "fam-a", pair_resolved=True),
        ]
        r = plan(prs)
        self.assertEqual(r["by_outcome"][ROUTE], [1, 5])
        self.assertEqual(r["unresolved_families"], ["fam-a"])

    def test_triage_never_counts_done(self):
        r = plan([PullRequest(1, "code", True, True)])
        self.assertEqual(r["done"], 0)
        self.assertEqual(plan([])["done"], 0)


if __name__ == "__main__":
    unittest.main()
