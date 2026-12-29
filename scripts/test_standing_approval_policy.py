import sys, unittest

sys.path.insert(0, "scripts")
from standing_approval_policy import StandingApproval, decide


def ap(**kw):
    d = dict(
        action_class="merge",
        scope_prefix="repo:code/",
        expires_at=100,
        max_uses=2,
        granted_by="owner",
    )
    d.update(kw)
    return StandingApproval(**d)


class T(unittest.TestCase):
    def test_covered_use(self):
        a = ap()
        self.assertEqual(decide([a], "merge", "repo:code/pr/1", 10), "standing")
        self.assertEqual(a.uses, 1)

    def test_class_mismatch_falls_back(self):
        self.assertEqual(
            decide([ap()], "delete", "repo:code/", 10), "owner-review-once"
        )

    def test_scope_outside_falls_back(self):
        self.assertEqual(
            decide([ap()], "merge", "repo:other/pr/1", 10), "owner-review-once"
        )

    def test_expiry_boundary(self):
        a = ap()
        self.assertEqual(decide([a], "merge", "repo:code/x", 99), "standing")
        self.assertEqual(decide([a], "merge", "repo:code/x", 100), "owner-review-once")

    def test_use_cap(self):
        a = ap(max_uses=1)
        decide([a], "merge", "repo:code/x", 1)
        self.assertEqual(decide([a], "merge", "repo:code/x", 2), "owner-review-once")

    def test_revoke_immediate(self):
        a = ap()
        a.revoke(5)
        self.assertEqual(decide([a], "merge", "repo:code/x", 6), "owner-review-once")

    def test_audit_records_uses_and_refusals(self):
        a = ap()
        a.use("merge", "repo:code/x", 1)
        a.use("delete", "repo:code/x", 2)
        self.assertEqual([e[3] for e in a.audit], ["covered", "class-mismatch"])

    def test_no_approvals_means_once(self):
        self.assertEqual(decide([], "merge", "repo:code/x", 1), "owner-review-once")


if __name__ == "__main__":
    unittest.main()
