import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pg_ddl_migration_lint import lint_migration, split_statements


class PgDdlMigrationLint(unittest.TestCase):
    def rules(self, sql, **kw):
        return {f["rule"] for f in lint_migration(sql, **kw)}

    def test_guarded_ddl_ok(self):
        sql = ("BEGIN; SET LOCAL lock_timeout = '2s'; "
               "ALTER TABLE users ADD COLUMN nick TEXT; COMMIT;")
        self.assertEqual(lint_migration(sql), [])

    def test_unguarded_alter_flagged(self):
        self.assertEqual(
            self.rules("ALTER TABLE users ADD COLUMN nick TEXT;"),
            {"ddl-without-lock-timeout"})

    def test_drop_and_truncate_flagged(self):
        sql = "DROP TABLE old; TRUNCATE TABLE staging;"
        self.assertEqual(self.rules(sql), {"ddl-without-lock-timeout"})
        self.assertEqual(len(lint_migration(sql)), 2)

    def test_lock_timeout_zero_flagged(self):
        sql = ("SET LOCAL lock_timeout = 0; "
               "ALTER TABLE users ADD COLUMN nick TEXT;")
        self.assertIn("lock-timeout-zero", self.rules(sql))

    def test_lock_timeout_resets_after_commit(self):
        sql = ("BEGIN; SET LOCAL lock_timeout = '2s'; "
               "ALTER TABLE a ADD COLUMN x INT; COMMIT; "
               "ALTER TABLE b ADD COLUMN y INT;")
        self.assertEqual(self.rules(sql), {"ddl-without-lock-timeout"})

    def test_non_concurrent_index_flagged(self):
        self.assertEqual(
            self.rules("CREATE INDEX idx ON users (nick);"),
            {"non-concurrent-index"})

    def test_concurrent_index_outside_txn_ok(self):
        sql = "CREATE UNIQUE INDEX CONCURRENTLY idx ON users (nick);"
        self.assertEqual(lint_migration(sql), [])

    def test_concurrent_index_inside_txn_flagged(self):
        sql = ("BEGIN; CREATE INDEX CONCURRENTLY idx ON users (nick); "
               "COMMIT;")
        self.assertEqual(self.rules(sql),
                         {"concurrent-index-in-transaction"})

    def test_production_table_scoping(self):
        sql = "CREATE INDEX idx ON scratch (x);"
        self.assertEqual(
            lint_migration(sql, production_tables=["users"]), [])
        self.assertEqual(
            self.rules(sql, production_tables=["scratch"]),
            {"non-concurrent-index"})

    def test_split_respects_quoted_semicolons(self):
        stmts = split_statements("SELECT ';'; SELECT 2;")
        self.assertEqual(len(stmts), 2)


if __name__ == "__main__":
    unittest.main()
