import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from rls_force_audit import BAD, GOOD, audit_sql, findings  # noqa: E402


class TestAudit(unittest.TestCase):
    def test_good_corpus_clean(self):
        errors, _ = findings(audit_sql(GOOD))
        self.assertEqual(errors, [])

    def test_enabled_without_force_flagged(self):
        errors, _ = findings(audit_sql(BAD))
        self.assertEqual(len(errors), 2, errors)

    def test_no_force_reopens_gap(self):
        sql = """
ALTER TABLE a.t ENABLE ROW LEVEL SECURITY;
ALTER TABLE a.t FORCE ROW LEVEL SECURITY;
ALTER TABLE a.t NO FORCE ROW LEVEL SECURITY;
"""
        errors, _ = findings(audit_sql(sql))
        self.assertEqual(len(errors), 1, errors)

    def test_disable_clears_requirement(self):
        sql = """
ALTER TABLE a.t ENABLE ROW LEVEL SECURITY;
ALTER TABLE a.t DISABLE ROW LEVEL SECURITY;
"""
        errors, _ = findings(audit_sql(sql))
        self.assertEqual(errors, [])

    def test_comments_and_strings_ignored(self):
        sql = """
-- ALTER TABLE a.t ENABLE ROW LEVEL SECURITY;
SELECT 'ALTER TABLE a.u ENABLE ROW LEVEL SECURITY';
/* ALTER TABLE a.v ENABLE ROW LEVEL SECURITY; */
"""
        errors, _ = findings(audit_sql(sql))
        self.assertEqual(errors, [])

    def test_unqualified_and_quoted_names(self):
        sql = """
ALTER TABLE jobs ENABLE ROW LEVEL SECURITY;
ALTER TABLE "fleet"."runs" ENABLE ROW LEVEL SECURITY;
ALTER TABLE "fleet"."runs" FORCE ROW LEVEL SECURITY;
"""
        errors, _ = findings(audit_sql(sql))
        self.assertEqual(len(errors), 1, errors)
        self.assertIn("jobs", errors[0])

    def test_state_folds_across_files(self):
        state = audit_sql(
            "ALTER TABLE a.t ENABLE ROW LEVEL SECURITY;")
        audit_sql("ALTER TABLE a.t FORCE ROW LEVEL SECURITY;", state)
        errors, _ = findings(state)
        self.assertEqual(errors, [])

    def test_force_without_enable_is_note(self):
        errors, notes = findings(audit_sql(
            "ALTER TABLE a.t FORCE ROW LEVEL SECURITY;"))
        self.assertEqual(errors, [])
        self.assertEqual(len(notes), 1, notes)


if __name__ == "__main__":
    unittest.main()
