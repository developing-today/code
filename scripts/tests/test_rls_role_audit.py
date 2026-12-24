"""RLS role audit tests (#24838)."""

import importlib.util
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rls_role_audit.py"
spec = importlib.util.spec_from_file_location("rls_role_audit", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class RlsRoleAuditTest(unittest.TestCase):
    def test_default_deny_contract_passes(self):
        sql = """
        -- prose: service_role (BYPASSRLS); no CREATE POLICY yet
        create role fleet_runtime nologin noinherit nobypassrls;
        grant fleet_runtime to authenticator;
        grant all on agent.lanes to service_role;
        """
        findings = mod.audit_sql(sql)
        self.assertEqual(findings["errors"], [])
        self.assertTrue(findings["runtime_membership"])
        self.assertEqual(len(findings["service_role_grants"]), 1)
        self.assertEqual(findings["policies"], [])

    def test_bypassrls_role_creation_fails(self):
        findings = mod.audit_sql("create role app login bypassrls;")
        self.assertEqual(len(findings["errors"]), 1)
        self.assertIn("BYPASSRLS", findings["errors"][0])

    def test_superuser_and_replication_fail(self):
        findings = mod.audit_sql(
            "alter role app superuser; create user rep replication;"
        )
        self.assertEqual(len(findings["errors"]), 2)

    def test_nobypassrls_is_not_bypassrls(self):
        findings = mod.audit_sql(
            "create role app nologin nosuperuser noreplication "
            "nobypassrls;"
        )
        self.assertEqual(findings["errors"], [])

    def test_fleet_runtime_dropped_attribute_fails(self):
        findings = mod.audit_sql(
            "alter role fleet_runtime nologin nobypassrls;"
        )
        self.assertEqual(len(findings["errors"]), 1)
        self.assertIn("NOINHERIT", findings["errors"][0])

    def test_allow_all_policy_fails(self):
        findings = mod.audit_sql(
            "create policy open_door on agent.lanes using (true);"
        )
        self.assertEqual(len(findings["errors"]), 1)
        self.assertIn("allow-all", findings["errors"][0])

    def test_scoped_policy_passes_and_counts(self):
        sql = """
        create policy lane_owner on agent.lanes
          for select to fleet_runtime
          using (owner_id = current_setting('app.owner')::uuid);
        grant select on agent.lanes to fleet_runtime;
        """
        findings = mod.audit_sql(sql)
        self.assertEqual(findings["errors"], [])
        self.assertEqual(len(findings["policies"]), 1)

    def test_runtime_grant_without_policy_fails(self):
        findings = mod.audit_sql(
            "grant select on agent.lanes to fleet_runtime;"
        )
        self.assertEqual(len(findings["errors"]), 1)
        self.assertIn("no CREATE POLICY", findings["errors"][0])

    def test_comments_and_strings_do_not_count(self):
        sql = """
        /* create role evil bypassrls; */
        -- create policy x on t using (true);
        do $$ begin raise exception 'provision BYPASSRLS first'; end $$;
        select rolbypassrls from pg_roles;
        """
        findings = mod.audit_sql(sql)
        self.assertEqual(findings["errors"], [])
        self.assertEqual(findings["roles"], [])

    def test_audit_paths_aggregates_corpus(self):
        with tempfile.TemporaryDirectory() as tmp:
            a = Path(tmp) / "a.sql"
            b = Path(tmp) / "b.sql"
            a.write_text(
                "create role fleet_runtime nologin noinherit "
                "nobypassrls;\ngrant fleet_runtime to authenticator;\n"
            )
            b.write_text("grant all on agent.lanes to service_role;\n")
            report = mod.audit_paths([str(a), str(b)])
        self.assertEqual(report["errors"], [])
        self.assertTrue(report["runtime_defined"])
        self.assertTrue(report["runtime_membership"])
        self.assertEqual(report["service_role_grant_count"], 1)
        self.assertEqual(report["policy_count"], 0)


if __name__ == "__main__":
    unittest.main()
