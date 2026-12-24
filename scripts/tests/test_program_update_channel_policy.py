import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from program_update_channel_policy import (
    Candidate,
    InstallRecord,
    PINNED,
    TRACKING,
    apply_update,
    discover,
    evaluate_update,
    rollback,
)


def install(policy=TRACKING):
    return InstallRecord(
        "alice", "notes", "v1", policy, "abi1", frozenset({"storage"}), 10, 100
    )


def cand(**kw):
    base = dict(
        author_key="alice",
        name="notes",
        identity="v2",
        abi="abi1",
        capabilities=frozenset({"storage"}),
    )
    base.update(kw)
    return Candidate(**base)


class T(unittest.TestCase):
    def test_tracking_in_envelope_applies_and_preserves_policy(self):
        updated, d = apply_update(install(), cand(quota_cost=5))
        self.assertEqual(d.status, "apply")
        self.assertEqual((updated.identity, updated.policy), ("v2", TRACKING))
        self.assertEqual(updated.quota_used, 15)

    def test_pinned_reports_availability_only(self):
        d = discover(install(PINNED), cand())
        self.assertEqual(d.status, "report_only")
        updated, d2 = apply_update(install(PINNED), cand())
        self.assertEqual(updated.identity, "v1")
        self.assertEqual(d2.status, "report_only")

    def test_fork_is_not_an_update(self):
        d = evaluate_update(install(), cand(author_key="bob"))
        self.assertEqual(d.status, "not_update")

    def test_background_fetch_refused(self):
        d = discover(install(), cand(), owner_action=False)
        self.assertEqual(d.status, "refuse")
        self.assertIn("background_fetch_refused", d.reasons)

    def test_verification_failure_never_overridable(self):
        d = evaluate_update(install(), cand(signature_ok=False), owner_approval=True)
        self.assertEqual(d.status, "refuse")
        self.assertIn("verification_failed:signature", d.reasons)

    def test_out_of_envelope_names_terms_and_changelog_absence(self):
        c = cand(
            abi="abi2",
            capabilities=frozenset({"storage", "network"}),
            migration_ok=False,
            quota_cost=1000,
        )
        d = evaluate_update(install(), c)
        self.assertEqual(d.status, "approval_required")
        for term in (
            "abi_descriptor_changed",
            "capabilities_widened",
            "migration_failed",
            "quota_exceeded",
        ):
            self.assertIn(term, d.reasons)
        self.assertEqual(d.changelog, "no changelog provided")
        self.assertEqual(d.capability_delta, ("network",))
        updated, d2 = apply_update(install(), c, owner_approval=True)
        self.assertEqual(d2.status, "apply")
        self.assertEqual(updated.identity, "v2")

    def test_path_independence_and_rollback(self):
        a = evaluate_update(install(), cand(source="file"))
        b = evaluate_update(install(), cand(source="registry"))
        self.assertEqual(a, b)
        updated, _ = apply_update(install(), cand())
        self.assertEqual(rollback(updated, install()).identity, "v1")
        with self.assertRaises(ValueError):
            rollback(updated, InstallRecord("bob", "notes", "v1"))


if __name__ == "__main__":
    unittest.main()
