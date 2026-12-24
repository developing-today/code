import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from rls_app_role_guard import check  # noqa: E402

OK = {
    "app_role": {"name": "fleet_app", "bypassrls": False, "is_table_owner": False},
    "rls_enabled_tables": ["agent.tasks"],
    "policies": {"agent.tasks": ["fleet_app_tenant_rw"]},
    "service_role_paths": ["migrations"],
    "enumerated_admin_paths": ["migrations"],
    "app_role_grants": [{"object": "agent.tasks", "privilege": "SELECT"}],
}


class TestRlsAppRole(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(check(copy.deepcopy(OK)), [])

    def test_no_role(self):
        r = copy.deepcopy(OK)
        r["app_role"] = {}
        self.assertTrue(any("no dedicated" in f for f in check(r)))

    def test_platform_role(self):
        r = copy.deepcopy(OK)
        r["app_role"]["name"] = "service_role"
        self.assertTrue(any("platform role" in f for f in check(r)))

    def test_bypassrls(self):
        r = copy.deepcopy(OK)
        r["app_role"]["bypassrls"] = True
        self.assertTrue(any("BYPASSRLS" in f for f in check(r)))

    def test_owner(self):
        r = copy.deepcopy(OK)
        r["app_role"]["is_table_owner"] = True
        self.assertTrue(any("owns" in f for f in check(r)))

    def test_missing_policy(self):
        r = copy.deepcopy(OK)
        r["policies"] = {}
        self.assertTrue(any("no app-role policy" in f for f in check(r)))

    def test_unenumerated_service_role_path(self):
        r = copy.deepcopy(OK)
        r["service_role_paths"] = ["migrations", "pm-aggregator"]
        self.assertTrue(any("pm-aggregator" in f for f in check(r)))

    def test_all_grant(self):
        r = copy.deepcopy(OK)
        r["app_role_grants"] = [{"object": "agent.tasks", "privilege": "ALL"}]
        self.assertTrue(any("least-privilege" in f for f in check(r)))


if __name__ == "__main__":
    unittest.main()
