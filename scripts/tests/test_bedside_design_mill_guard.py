import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bedside_design_mill_guard import evaluate

OK = {
    "traffic_moved": False,
    "access_changed": False,
    "stable_requirement_ids": True,
    "every_statement_mapped": True,
    "built_deployed_verified_conflated": False,
    "reviewed_identity_permissions": True,
    "reviewed_data_migration": True,
    "reviewed_event_history": True,
    "reviewed_credential_rotation": True,
    "reviewed_external_action_approval": True,
    "implementation_before_review": False,
    "external_action_without_authorization": False,
    "spec_closed_before_breakdown_verified": False,
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_ids(self):
        self.assertIn(
            "no-stable-requirement-ids",
            evaluate(dict(OK, stable_requirement_ids=False)),
        )

    def test_mapped(self):
        self.assertIn(
            "unmapped-source-statements",
            evaluate(dict(OK, every_statement_mapped=False)),
        )

    def test_conflated(self):
        self.assertIn(
            "built-deployed-verified-conflated",
            evaluate(dict(OK, built_deployed_verified_conflated=True)),
        )

    def test_review(self):
        self.assertIn(
            "unreviewed-before-implementation:credential_rotation",
            evaluate(dict(OK, reviewed_credential_rotation=False)),
        )

    def test_impl(self):
        self.assertIn(
            "implementation-before-design-review",
            evaluate(dict(OK, implementation_before_review=True)),
        )

    def test_external(self):
        self.assertIn(
            "external-action-without-authorization",
            evaluate(dict(OK, external_action_without_authorization=True)),
        )

    def test_closed(self):
        self.assertIn(
            "spec-closed-before-breakdown-verified",
            evaluate(dict(OK, spec_closed_before_breakdown_verified=True)),
        )


if __name__ == "__main__":
    unittest.main()
