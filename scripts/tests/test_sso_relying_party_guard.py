import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from sso_relying_party_guard import evaluate

OK = {
    "redesigns_identity": False,
    "accounts_per_person": 1,
    "parallel_role_system": False,
    "roles_used": ["owner", "agent", "read-only"],
    "surface_flows": {
        "browser-dashboard": "auth-code-pkce",
        "service-to-service": "service-token",
        "native-sync": "device",
    },
    "gate_relaxable_without_redesign": True,
    "agent_role": "agent",
    "agent_scope_bounded": True,
    "identity_gaps_filed_elsewhere": False,
    "link_table_home": "tenancy-db",
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_redesign(self):
        self.assertIn(
            "identity-redesigned-here", evaluate(dict(OK, redesigns_identity=True))
        )

    def test_one_account(self):
        self.assertIn(
            "person-not-one-tenancy-account", evaluate(dict(OK, accounts_per_person=3))
        )

    def test_roles(self):
        self.assertIn(
            "parallel-role-system", evaluate(dict(OK, parallel_role_system=True))
        )
        self.assertIn(
            "role-outside-1253-vocabulary", evaluate(dict(OK, roles_used=["superuser"]))
        )

    def test_surface_flows(self):
        flows = dict(OK["surface_flows"])
        del flows["native-sync"]
        self.assertIn(
            "surface-flow-undeclared", evaluate(dict(OK, surface_flows=flows))
        )

    def test_gate(self):
        self.assertIn(
            "gate-not-relaxable",
            evaluate(dict(OK, gate_relaxable_without_redesign=False)),
        )

    def test_agent(self):
        self.assertIn("agent-identity-unscoped", evaluate(dict(OK, agent_role="owner")))
        self.assertIn(
            "agent-identity-unscoped", evaluate(dict(OK, agent_scope_bounded=False))
        )

    def test_gaps_and_link_home(self):
        self.assertIn(
            "gap-not-filed-on-9077",
            evaluate(dict(OK, identity_gaps_filed_elsewhere=True)),
        )
        self.assertIn(
            "link-table-home-wrong", evaluate(dict(OK, link_table_home="per-surface"))
        )


if __name__ == "__main__":
    unittest.main()
