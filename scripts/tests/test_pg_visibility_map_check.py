import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
import pg_visibility_map_check as check


class PgVisibilityMapCheckTests(unittest.TestCase):
    def test_audit_sql_covers_both_checks_per_relation(self):
        sql = check.build_audit_sql(["public.orders", "accounts"])
        self.assertIn("pg_check_visible('public.orders'::regclass)", sql)
        self.assertIn("pg_check_frozen('public.orders'::regclass)", sql)
        self.assertIn("pg_check_visible('accounts'::regclass)", sql)
        self.assertIn("pg_check_frozen('accounts'::regclass)", sql)

    def test_relation_validation_rejects_injection(self):
        for relation in (
            "orders; DROP TABLE users",
            "public.orders--",
            "public.'orders'",
            "a.b.c",
            "",
        ):
            with self.subTest(relation=relation):
                with self.assertRaises(ValueError):
                    check.validate_relation(relation)

    def test_empty_relation_list_is_rejected(self):
        with self.assertRaises(ValueError):
            check.build_audit_sql([])

    def test_clean_rows_produce_no_findings(self):
        rows = [
            {"relation": "public.orders", "check_name": "visible", "corrupt_tids": 0},
            {"relation": "public.orders", "check_name": "frozen", "corrupt_tids": 0},
        ]
        self.assertEqual(check.assess_results(rows), [])

    def test_corrupt_rows_name_remediation_once_per_relation(self):
        rows = [
            {"relation": "public.orders", "check_name": "visible", "corrupt_tids": 3},
            {"relation": "public.orders", "check_name": "frozen", "corrupt_tids": 1},
        ]
        findings = check.assess_results(rows)
        self.assertEqual(len(findings), 3)
        self.assertEqual(
            sum("pg_truncate_visibility_map" in finding for finding in findings),
            1,
        )
        self.assertTrue(any("VACUUM public.orders;" in finding for finding in findings))

    def test_unknown_check_is_rejected(self):
        with self.assertRaises(ValueError):
            check.assess_results(
                [{"relation": "orders", "check_name": "bogus", "corrupt_tids": 1}]
            )

    def test_negative_count_is_rejected(self):
        with self.assertRaises(ValueError):
            check.assess_results(
                [{"relation": "orders", "check_name": "visible", "corrupt_tids": -1}]
            )

    def test_remediation_sql_validates_relation(self):
        with self.assertRaises(ValueError):
            check.remediation_sql("orders; VACUUM users")


if __name__ == "__main__":
    unittest.main()
