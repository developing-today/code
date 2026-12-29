import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import pm_supabase_migration_guard as guard


class MigrationGuardTest(unittest.TestCase):
    def plan(self):
        return copy.deepcopy(guard.GOOD_PLAN)

    def test_good_plan_clean(self):
        self.assertEqual(guard.evaluate(self.plan()), [])

    def test_local_only_copy_refused(self):
        p = self.plan()
        p["stores"][0]["only_copy_is_local_file"] = True
        self.assertTrue(any("only copy" in f for f in guard.evaluate(p)))

    def test_migrated_store_needs_schema(self):
        p = self.plan()
        p["stores"][0]["schema"] = None
        self.assertTrue(any("schema" in f for f in guard.evaluate(p)))

    def test_local_role_after_migration(self):
        p = self.plan()
        p["stores"][0]["local_role"] = "source-of-truth"
        self.assertTrue(any("cache/export/view" in f for f in guard.evaluate(p)))

    def test_orchestration_export_and_contract(self):
        p = self.plan()
        p["orchestration_json_generated_export"] = False
        p["dashboard_contract_preserved"] = False
        self.assertEqual(len(guard.evaluate(p)), 2)

    def test_aggregator_semantics_preserved(self):
        p = self.plan()
        p["aggregator_semantics_preserved"] = False
        self.assertTrue(any("semantics" in f for f in guard.evaluate(p)))

    def test_feed_db_first(self):
        p = self.plan()
        p["feed_db_first"] = False
        p["feed_json_transported_as_source"] = True
        self.assertEqual(len(guard.evaluate(p)), 2)

    def test_backlog_markdown_is_view(self):
        p = self.plan()
        p["backlog_markdown_is_view"] = False
        self.assertTrue(any("view" in f for f in guard.evaluate(p)))


if __name__ == "__main__":
    unittest.main()
