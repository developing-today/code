import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bedside_defaults_research_guard import (
    Proposal,
    RefreshPlan,
    ResearchJob,
    Setting,
    refresh_enabled,
    validate,
)


def sound(**kw):
    base = dict(
        settings=[Setting("theme", "override")],
        proposals=[Proposal("p1", "pending")],
        plan=RefreshPlan(include=("a",)),
        jobs=[ResearchJob("j1", evidence_provenance="u:1")],
    )
    base.update(kw)
    return validate(**base)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(sound(preserved_choices=("custom",)), [])

    def test_unlabelled_state_named(self):
        self.assertTrue(sound(settings=[Setting("x", "whatever")]))

    def test_unknown_scope_and_unversioned(self):
        self.assertTrue(sound(settings=[Setting("x", "default", "galaxy")]))
        self.assertTrue(sound(settings=[Setting("x", "default", contract_version=0)]))

    def test_cancelled_disabled_not_bulk_accepted(self):
        self.assertTrue(sound(proposals=[Proposal("p", "cancelled", True)]))
        self.assertTrue(sound(proposals=[Proposal("p", "disabled", True)]))
        self.assertEqual(sound(proposals=[Proposal("p", "cancelled")]), [])

    def test_auto_refresh_off_by_default(self):
        self.assertFalse(refresh_enabled(RefreshPlan()))
        self.assertTrue(refresh_enabled(RefreshPlan(auto_refresh_opt_in=True)))

    def test_include_exclude_overlap(self):
        self.assertTrue(sound(plan=RefreshPlan(include=("a",), exclude=("a",))))

    def test_research_context_and_provenance(self):
        self.assertTrue(
            sound(
                jobs=[
                    ResearchJob("j", context_permitted=False, evidence_provenance="u")
                ]
            )
        )
        self.assertTrue(sound(jobs=[ResearchJob("j")]))

    def test_preserved_choice_kinds(self):
        self.assertTrue(sound(preserved_choices=("accepted",)))


if __name__ == "__main__":
    unittest.main()
