"""D1 Gateway compatibility tests.

Oracle: a D1 Gateway request is one Hrana transaction batch with the
configured endpoint and no cross-request baton; a history page archives
its prior payload from one CTE and uses no TEMP table.
"""

import io
import json
import os
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

import load_rows
import turso_client


D1_GATEWAY_URL = "https://d1-gateway.example.invalid/db/fleet-mirror/v2/pipeline"


class FakeResponse:
    def __init__(self, body):
        self.body = json.dumps(body).encode()

    def __enter__(self):
        return self

    def __exit__(self, *_args):
        return False

    def read(self):
        return self.body


class RuntimeExportD1GatewayTests(unittest.TestCase):
    def test_client_sends_one_atomic_batch_to_the_configured_gateway(self):
        body = {
            "baton": None,
            "results": [
                {
                    "type": "ok",
                    "response": {
                        "type": "batch",
                        "result": {
                            "step_results": [
                                {"cols": [], "rows": [], "affected_row_count": 0},
                                {"cols": [], "rows": [], "affected_row_count": 1},
                                {
                                    "cols": [{"name": "count"}],
                                    "rows": [[{"type": "integer", "value": "3"}]],
                                    "affected_row_count": 0,
                                },
                                {"cols": [], "rows": [], "affected_row_count": 0},
                            ],
                            "step_errors": [None, None, None, None],
                        },
                    },
                },
                {"type": "ok", "response": {"type": "close"}},
            ],
        }
        with patch.dict(
            os.environ, {"RDE_D1GW_URL": D1_GATEWAY_URL, "RDE_TURSO_URL": ""}
        ):
            client = turso_client.Turso()
        client._token = "test-token"
        with patch(
            "turso_client.urllib.request.urlopen", return_value=FakeResponse(body)
        ) as open_url:
            result = client.execute(
                [
                    ("INSERT INTO mirror_test (id) VALUES (?)", ["one"]),
                    ("SELECT count(*) AS count FROM mirror_test", []),
                ]
            )

        request = open_url.call_args.args[0]
        self.assertEqual(request.full_url, D1_GATEWAY_URL)
        self.assertEqual(request.get_header("Authorization"), "Bearer test-token")
        payload = json.loads(request.data)
        self.assertNotIn("baton", payload)
        self.assertEqual(payload["requests"][0]["type"], "batch")
        steps = payload["requests"][0]["batch"]["steps"]
        self.assertEqual(steps[0]["stmt"]["sql"], "BEGIN IMMEDIATE")
        self.assertEqual(steps[-1]["stmt"]["sql"], "COMMIT")
        self.assertEqual(len(result), 2)
        self.assertEqual(result[1]["rows"], [{"count": "3"}])

    def test_history_page_stages_many_rows_in_one_statement(self):
        class Recorder:
            def __init__(self):
                self.statements = []

            def execute(self, statements):
                self.statements = statements
                return []

        recorder = Recorder()
        spec = {
            "table": "agent.mirror_scheduler_jobs",
            "conflict": ["job_id"],
            "jsonb_cols": ["payload"],
            "hash_payload": True,
            "history_table": "agent.mirror_history_scheduler_jobs",
            "rows": [
                {"job_id": f"job-{i}", "payload": {"name": f"job-{i}"}}
                for i in range(150)
            ],
        }
        with (
            patch("load_rows.turso_client.ensure_tables_sql", return_value=[]),
            patch("load_rows.turso_client.client", return_value=recorder),
            patch("sys.stdin", io.StringIO(json.dumps(spec))),
        ):
            load_rows.main([])

        staging = [
            (sql, args)
            for sql, args in recorder.statements
            if sql.startswith("WITH rde_incoming")
        ]
        self.assertEqual(len(staging), 1)
        self.assertEqual(staging[0][0].count("), ("), 149)
        self.assertIn("INSERT INTO agent_mirror_history_scheduler_jobs", staging[0][0])
        # 150 rows x (conflict key + payload_hash), plus the trailing
        # valid_to placeholder in the archive SELECT.
        self.assertEqual(len(staging[0][1]), 150 * 2 + 1)
        self.assertFalse(
            any("TEMP" in sql.upper() for sql, _args in recorder.statements)
        )
        self.assertLess(len(recorder.statements), 20)

    def test_history_cte_preserves_old_payload_and_updates_current_row(self):
        with tempfile.TemporaryDirectory() as tmp:
            database = os.path.join(tmp, "mirror.sqlite")
            with patch.dict(
                os.environ,
                {"RDE_TURSO_URL": f"file:{database}", "RDE_D1GW_URL": ""},
            ):
                for payload in ({"name": "old"}, {"name": "new"}):
                    spec = {
                        "table": "agent.mirror_scheduler_jobs",
                        "conflict": ["job_id"],
                        "jsonb_cols": ["payload"],
                        "hash_payload": True,
                        "history_table": "agent.mirror_history_scheduler_jobs",
                        "rows": [{"job_id": "job-1", "payload": payload}],
                    }
                    with patch("sys.stdin", io.StringIO(json.dumps(spec))):
                        load_rows.main([])
                load_rows.turso_client._CLIENT._conn.close()
                load_rows.turso_client._CLIENT = None

            with sqlite3.connect(database) as connection:
                current = connection.execute(
                    "SELECT payload FROM agent_mirror_scheduler_jobs WHERE job_id = 'job-1'"
                ).fetchone()
                history = connection.execute(
                    "SELECT payload FROM agent_mirror_history_scheduler_jobs WHERE job_id = 'job-1'"
                ).fetchall()
            self.assertEqual(current[0], json.dumps({"name": "new"}))
            self.assertEqual(history, [(json.dumps({"name": "old"}),)])


if __name__ == "__main__":
    unittest.main()
