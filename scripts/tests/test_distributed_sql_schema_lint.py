import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from distributed_sql_schema_lint import lint_client, lint_schema


class DistributedSqlSchemaLint(unittest.TestCase):
    def schema_rules(self, sql, **kw):
        return {f["rule"] for f in lint_schema(sql, **kw)}

    def client_rules(self, code):
        return {f["rule"] for f in lint_client(code)}

    def test_serial_pk_range_partitioned_flagged(self):
        sql = ("CREATE TABLE events (id BIGSERIAL PRIMARY KEY, body TEXT) "
               "PARTITION BY RANGE (id);")
        self.assertEqual(self.schema_rules(sql),
                         {"monotonic-pk-hotspot"})

    def test_serial_pk_high_write_flagged(self):
        sql = "CREATE TABLE events (id SERIAL PRIMARY KEY);"
        self.assertEqual(
            self.schema_rules(sql, high_write_tables=["events"]),
            {"monotonic-pk-hotspot"})

    def test_serial_pk_quiet_table_ok(self):
        sql = "CREATE TABLE config (id SERIAL PRIMARY KEY, k TEXT);"
        self.assertEqual(lint_schema(sql), [])

    def test_uuid_pk_ok(self):
        sql = ("CREATE TABLE events (id UUID PRIMARY KEY) "
               "PARTITION BY RANGE (id);")
        self.assertEqual(lint_schema(sql), [])

    def test_identity_pk_flagged(self):
        sql = ("CREATE TABLE t (id BIGINT GENERATED ALWAYS AS IDENTITY "
               "PRIMARY KEY) PARTITION BY RANGE (id);")
        self.assertEqual(self.schema_rules(sql),
                         {"monotonic-pk-hotspot"})

    def test_non_pk_serial_ok(self):
        sql = ("CREATE TABLE t (id UUID PRIMARY KEY, seq BIGSERIAL) "
               "PARTITION BY RANGE (id);")
        self.assertEqual(lint_schema(sql), [])

    def test_client_without_40001_flagged(self):
        code = "run_in_transaction(lambda tx: tx.execute(sql))"
        self.assertEqual(self.client_rules(code),
                         {"missing-40001-retry"})

    def test_client_no_transaction_ok(self):
        self.assertEqual(lint_client("conn.execute(sql)"), [])

    def test_client_bounded_retry_with_backoff_ok(self):
        code = ("for attempt in range(5):\n"
                "    try: run_in_transaction(fn)\n"
                "    except SerializationFailure: "
                "sleep(backoff(attempt))\n")
        self.assertEqual(lint_client(code), [])

    def test_client_unbounded_no_backoff_flagged(self):
        code = ("while True:\n"
                "    try: run_in_transaction(fn)\n"
                "    except SerializationFailure: continue\n")
        self.assertEqual(self.client_rules(code),
                         {"unbounded-40001-retry",
                          "retry-without-backoff"})


if __name__ == "__main__":
    unittest.main()
