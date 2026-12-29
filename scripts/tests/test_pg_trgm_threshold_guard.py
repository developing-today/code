import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import pg_trgm_threshold_guard as guard  # noqa: E402


def codes(findings):
    return {f.code for f in findings}


class TrgmThresholdGuardTest(unittest.TestCase):
    def test_set_local_in_transaction_passes(self):
        sql = (
            "BEGIN;\n"
            "SET LOCAL pg_trgm.word_similarity_threshold = 0.6;\n"
            "SELECT * FROM docs WHERE title <% 'probe';\n"
            "COMMIT;"
        )
        self.assertEqual(guard.errors(guard.validate_sql(sql)), [])

    def test_session_set_leaks(self):
        for sql in (
            "SET pg_trgm.similarity_threshold = 0.4;",
            "SET SESSION pg_trgm.similarity_threshold TO 0.4;",
            "SELECT set_config('pg_trgm.similarity_threshold', '0.4', false);",
        ):
            self.assertTrue(
                codes(guard.validate_sql(sql))
                & {"session-set-threshold", "set-config-session-threshold"},
                sql,
            )

    def test_set_local_outside_transaction(self):
        sql = "SET LOCAL pg_trgm.similarity_threshold = 0.4;"
        self.assertIn("set-local-outside-transaction", codes(guard.validate_sql(sql)))
        sql = "SELECT set_config('pg_trgm.similarity_threshold', '0.4', true);"
        self.assertIn("set-local-outside-transaction", codes(guard.validate_sql(sql)))

    def test_comments_and_strings_not_flagged(self):
        sql = (
            "-- SET pg_trgm.similarity_threshold = 0.1\n"
            "SELECT 'SET pg_trgm.similarity_threshold = 0.1';\n"
            "/* SET SESSION pg_trgm.similarity_threshold = 0.2 */"
        )
        self.assertEqual(guard.validate_sql(sql), [])

    def test_threshold_range_and_unknown_guc(self):
        sql = "BEGIN; SET LOCAL pg_trgm.similarity_threshold = 1.5;"
        self.assertIn("threshold-out-of-range", codes(guard.validate_sql(sql)))
        sql = "BEGIN; SET LOCAL pg_trgm.bogus_threshold = 0.5;"
        self.assertIn("unknown-threshold-guc", codes(guard.validate_sql(sql)))

    def test_index_opclass_pairing_and_concurrently(self):
        self.assertEqual(
            guard.errors(
                guard.validate_sql(
                    "CREATE INDEX CONCURRENTLY i ON docs "
                    "USING gin (title gin_trgm_ops);"
                )
            ),
            [],
        )
        self.assertIn(
            "trgm-opclass-method-mismatch",
            codes(
                guard.validate_sql(
                    "CREATE INDEX i ON docs USING gin (title gist_trgm_ops);"
                )
            ),
        )
        self.assertIn(
            "concurrent-index-in-transaction",
            codes(
                guard.validate_sql(
                    "BEGIN; CREATE INDEX CONCURRENTLY i ON docs "
                    "USING gist (title gist_trgm_ops);"
                )
            ),
        )

    def test_operator_without_index_warns(self):
        sql = "SELECT * FROM docs WHERE title <% 'probe';"
        self.assertIn(
            "similarity-without-trgm-index", codes(guard.validate_sql(sql, indexes=[]))
        )
        covered = [{"column": "title", "method": "gin", "opclass": "gin_trgm_ops"}]
        self.assertNotIn(
            "similarity-without-trgm-index",
            codes(guard.validate_sql(sql, indexes=covered)),
        )

    def test_templates(self):
        sql = guard.similarity_query("docs", "title")
        self.assertIn("SET LOCAL pg_trgm.word_similarity_threshold = $1", sql)
        self.assertIn("title <% $2", sql)
        self.assertEqual(guard.errors(guard.validate_sql(sql)), [])
        with self.assertRaises(ValueError):
            guard.similarity_query("docs; DROP TABLE x", "title")
        with self.assertRaises(ValueError):
            guard.similarity_query(
                "docs", "title", guc="pg_trgm.similarity_threshold", operator="<%"
            )
        self.assertIn(
            "USING gin (title gin_trgm_ops)", guard.index_ddl("docs", "title")
        )
        self.assertIn(
            "USING gist (title gist_trgm_ops)",
            guard.index_ddl("docs", "title", method="gist"),
        )


if __name__ == "__main__":
    unittest.main()
