import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cert_publish_gate_guard import PublishAction, validate


def act(**kw):
    base = dict(action_id="a1", verb="plan")
    base.update(kw)
    return PublishAction(**base)


class T(unittest.TestCase):
    def test_sound_plan(self):
        self.assertEqual(validate([act()]), [])

    def test_unknown_verb(self):
        self.assertTrue(validate([act(verb="push")]))

    def test_bundle_kinds(self):
        self.assertEqual(validate([act(bundle_kind="issuer")]), [])
        self.assertTrue(validate([act(bundle_kind="leaf")]))

    def test_declared_distribution_point(self):
        self.assertTrue(validate([act(distribution_point_declared=False)]))

    def test_read_only_verbs_do_not_mutate(self):
        for verb in ("plan", "status", "verify"):
            self.assertTrue(validate([act(verb=verb, mutates=True)]))
            self.assertEqual(validate([act(verb=verb)]), [])

    def test_apply_production_needs_gate(self):
        self.assertTrue(
            validate([act(verb="apply", mutates=True, production_target=True)])
        )
        self.assertEqual(
            validate(
                [
                    act(
                        verb="apply",
                        mutates=True,
                        production_target=True,
                        gate_cleared=True,
                    )
                ]
            ),
            [],
        )

    def test_apply_non_production_ungated(self):
        self.assertEqual(validate([act(verb="apply", mutates=True)]), [])

    def test_apply_matches_plan_and_staging(self):
        self.assertTrue(validate([act(verb="apply", matches_plan=False)]))
        self.assertTrue(validate([act(verb="apply", staging_matches=False)]))


if __name__ == "__main__":
    unittest.main()
