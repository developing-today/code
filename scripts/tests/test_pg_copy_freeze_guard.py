import pathlib, sys, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from pg_copy_freeze_guard import audit_plan, parse_copy, checklist, CopyFreezeError

GOOD = {
    "sql": "COPY t FROM STDIN (FREEZE)",
    "created_or_truncated_in_same_subtransaction": True,
    "snapshot_visibility_acknowledged": True,
}


class T(unittest.TestCase):
    def test_parse(self):
        p = parse_copy("COPY public.t (a,b) FROM STDIN WITH (FREEZE, FORMAT csv);")
        self.assertEqual(
            (p["table"], p["direction"], p["freeze"]), ("public.t", "FROM", True)
        )

    def test_good_plan(self):
        self.assertEqual(audit_plan(GOOD), [])

    def test_plain_copy_no_findings(self):
        self.assertEqual(audit_plan({"sql": "COPY t FROM STDIN"}), [])

    def test_copy_to_freeze(self):
        f = audit_plan({**GOOD, "sql": "COPY t TO STDOUT (FREEZE)"})
        self.assertTrue(any("COPY FROM" in x for x in f))

    def test_missing_subtransaction(self):
        f = audit_plan({"sql": GOOD["sql"], "snapshot_visibility_acknowledged": True})
        self.assertTrue(any("same subtransaction" in x for x in f))

    def test_visibility_not_acknowledged(self):
        f = audit_plan(
            {"sql": GOOD["sql"], "created_or_truncated_in_same_subtransaction": True}
        )
        self.assertTrue(any("visible to pre-existing" in x for x in f))

    def test_invisible_expectation_and_partitioned(self):
        f = audit_plan(
            {
                **GOOD,
                "expects_invisible_until_commit": True,
                "target_is_partitioned": True,
            }
        )
        self.assertEqual(len(f), 2)

    def test_bad_sql_and_checklist(self):
        with self.assertRaises(CopyFreezeError):
            parse_copy("SELECT 1")
        self.assertTrue(any("subtransaction" in c for c in checklist()))


if __name__ == "__main__":
    unittest.main()
