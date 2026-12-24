import os, sys, unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from orchestration_retirement_gate import (
    MACRO_RESIDUE,
    OPERATIONAL_RESIDUE,
    evaluate,
    self_check,
)


def codes(r):
    return {f["code"] for f in evaluate(r)}


def record(**kw):
    owners = {d: "stewardship-cycle" for d in OPERATIONAL_RESIDUE}
    owners.update({d: "program-tending" for d in MACRO_RESIDUE})
    base = {
        "residue_owners": owners,
        "project_reconcile_access_verified": True,
        "evidence_runs": {"stewardship-cycle": "r1", "program-tending": "r2"},
        "orchestration_pass_state": "enabled",
    }
    base.update(kw)
    return base


CHECK = {
    "carry_lists_produced": True,
    "project_reconcile_applied": True,
    "unowned_duties": [],
}


class T(unittest.TestCase):
    def test_clean_and_self_check(self):
        self.assertEqual(evaluate(record()), [])
        self.assertTrue(self_check())

    def test_residue_owners(self):
        r = record(residue_owners={})
        self.assertEqual(
            codes(r),
            {"retire-operational-residue-unowned", "retire-macro-residue-unowned"},
        )

    def test_reconcile_access_gate(self):
        r = record(project_reconcile_access_verified=False)
        self.assertEqual(codes(r), {"retire-reconcile-access-unverified"})

    def test_evidence_runs_required(self):
        r = record(evidence_runs={"stewardship-cycle": "r1"})
        self.assertEqual(codes(r), {"retire-no-evidence-run"})

    def test_deleted_not_disabled(self):
        r = record(orchestration_pass_state="deleted")
        self.assertEqual(codes(r), {"retire-deleted-not-disabled"})

    def test_disabled_before_gates(self):
        r = record(
            orchestration_pass_state="disabled",
            evidence_runs={},
            watchdog_roster_updated=True,
            post_retirement_check_ins=[CHECK, CHECK],
        )
        self.assertIn("retire-disabled-before-gates", codes(r))

    def test_post_retirement_gap_watch(self):
        bad = {
            "carry_lists_produced": False,
            "project_reconcile_applied": False,
            "unowned_duties": ["project-reconcile"],
        }
        r = record(
            orchestration_pass_state="disabled",
            watchdog_roster_updated=False,
            post_retirement_check_ins=[bad],
        )
        self.assertEqual(
            codes(r),
            {
                "retire-watchdog-roster-stale",
                "retire-check-ins-incomplete",
                "retire-carry-lists-missing",
                "retire-reconcile-not-applied",
                "retire-unowned-duties",
            },
        )


if __name__ == "__main__":
    unittest.main()
