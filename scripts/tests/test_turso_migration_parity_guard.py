import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from turso_migration_parity_guard import check  # noqa: E402

OK = {
    "tables": [
        {
            "name": "public.notes",
            "source_rows": 5,
            "target_rows": 5,
            "checksum_match": True,
            "cut_over": True,
            "dual_read_diff_clean": True,
            "rls_policies": True,
            "rls_translated": True,
            "writes_fenced": True,
        }
    ],
    "rollback_rehearsed": True,
    "left_on_supabase": [{"name": "agent.tasks", "reason": "keep-postgres"}],
}


class TestGuard(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(check(copy.deepcopy(OK)), [])

    def test_row_mismatch(self):
        r = copy.deepcopy(OK)
        r["tables"][0]["target_rows"] = 4
        self.assertTrue(any("row-count" in f for f in check(r)))

    def test_checksum_unverified(self):
        r = copy.deepcopy(OK)
        r["tables"][0]["checksum_match"] = False
        self.assertTrue(any("checksum" in f for f in check(r)))

    def test_dirty_dual_read(self):
        r = copy.deepcopy(OK)
        r["tables"][0]["dual_read_diff_clean"] = False
        self.assertTrue(any("dual-read" in f for f in check(r)))

    def test_rls_dropped(self):
        r = copy.deepcopy(OK)
        r["tables"][0]["rls_translated"] = False
        self.assertTrue(any("RLS" in f for f in check(r)))

    def test_unfenced_writes(self):
        r = copy.deepcopy(OK)
        r["tables"][0]["writes_fenced"] = False
        self.assertTrue(any("unfenced" in f for f in check(r)))

    def test_rollback_unrehearsed(self):
        r = copy.deepcopy(OK)
        r["rollback_rehearsed"] = False
        self.assertTrue(any("rollback" in f for f in check(r)))

    def test_leftover_unnamed(self):
        r = copy.deepcopy(OK)
        r["left_on_supabase"][0]["reason"] = None
        self.assertTrue(any("unnamed" in f for f in check(r)))

    def test_dropped_before_soak(self):
        r = copy.deepcopy(OK)
        r["source_dropped_before_soak"] = True
        self.assertTrue(any("soak" in f for f in check(r)))


if __name__ == "__main__":
    unittest.main()
