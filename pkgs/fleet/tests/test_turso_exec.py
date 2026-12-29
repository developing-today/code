"""Oracle: fleet-queue SQL is sent only to its D1 gateway endpoint."""

import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch


SCRIPT = Path(__file__).resolve().parents[1] / "turso-exec.py"
SPEC = importlib.util.spec_from_file_location("turso_exec", SCRIPT)
TURSO_EXEC = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(TURSO_EXEC)

D1_QUEUE_URL = "https://d1-gateway.developing-today.workers.dev/db/fleet-queue"


class TursoExecD1RouteTest(unittest.TestCase):
    def make_sql_file(self, directory):
        path = Path(directory) / "query.sql"
        path.write_text("SELECT 1\n", encoding="utf-8")
        settings = Path(directory) / ".config" / "turso" / "settings.json"
        settings.parent.mkdir(parents=True)
        settings.write_text(
            json.dumps({"token": "platform-token-for-test"}), encoding="utf-8"
        )
        return path

    @staticmethod
    def pipeline_reply():
        return json.dumps(
            {
                "results": [
                    {
                        "type": "ok",
                        "response": {
                            "type": "execute",
                            "result": {
                                "rows": [],
                                "affected_row_count": 0,
                                "last_insert_rowid": 0,
                            },
                        },
                    },
                    {"type": "ok", "response": {"type": "close"}},
                ]
            }
        )

    def test_fleet_queue_query_uses_the_d1_gateway_not_turso_platform(self):
        with tempfile.TemporaryDirectory() as directory:
            sql_file = self.make_sql_file(directory)
            calls = []

            def fake_req(method, url, token, body=None, **kwargs):
                calls.append((method, url, token, body, kwargs))
                if "api.turso.tech/" in url:
                    return 200, json.dumps({"jwt": "legacy-database-token"})
                return 200, self.pipeline_reply()

            env = {
                "HOME": directory,
                "TURSO_QUEUE_URL": D1_QUEUE_URL,
                "TURSO_QUEUE_TOKEN": "queue-token-for-test",
            }
            with (
                patch.dict(os.environ, env, clear=True),
                patch.object(
                    sys, "argv", ["turso-exec.py", "fleet-queue", str(sql_file)]
                ),
                patch.object(TURSO_EXEC, "req", side_effect=fake_req),
                patch("subprocess.run") as subprocess_run,
                contextlib.redirect_stdout(io.StringIO()),
            ):
                self.assertEqual(TURSO_EXEC.main(), 0)

            self.assertEqual(
                [(method, url, token) for method, url, token, _, _ in calls],
                [("POST", D1_QUEUE_URL + "/v2/pipeline", "queue-token-for-test")],
            )
            self.assertEqual(calls[0][3]["requests"][0]["stmt"]["sql"], "SELECT 1")
            subprocess_run.assert_not_called()

    def test_fleet_queue_rejects_a_turso_origin_before_secret_lookup_or_network(self):
        with tempfile.TemporaryDirectory() as directory:
            sql_file = self.make_sql_file(directory)
            env = {
                "HOME": directory,
                "TURSO_QUEUE_URL": "https://fleet-queue-dezren39.aws-us-east-1.turso.io",
            }
            with (
                patch.dict(os.environ, env, clear=True),
                patch.object(
                    sys, "argv", ["turso-exec.py", "fleet-queue", str(sql_file)]
                ),
                patch.object(
                    TURSO_EXEC,
                    "req",
                    side_effect=lambda *args, **kwargs: (
                        200,
                        json.dumps({"jwt": "legacy-database-token"})
                        if "api.turso.tech/" in args[1]
                        else self.pipeline_reply(),
                    ),
                ) as request,
                patch("subprocess.run") as subprocess_run,
                contextlib.redirect_stderr(io.StringIO()),
            ):
                result = TURSO_EXEC.main()

            self.assertEqual(result, 1)
            request.assert_not_called()
            subprocess_run.assert_not_called()

    def test_other_database_keeps_the_existing_turso_platform_route(self):
        with tempfile.TemporaryDirectory() as directory:
            sql_file = self.make_sql_file(directory)
            calls = []

            def fake_req(method, url, token, body=None, **kwargs):
                calls.append((method, url, token, body, kwargs))
                if "api.turso.tech/" in url:
                    return 200, json.dumps({"jwt": "legacy-database-token"})
                return 200, self.pipeline_reply()

            env = {"HOME": directory}
            with (
                patch.dict(os.environ, env, clear=True),
                patch.object(sys, "argv", ["turso-exec.py", "other-db", str(sql_file)]),
                patch.object(TURSO_EXEC, "req", side_effect=fake_req),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                self.assertEqual(TURSO_EXEC.main(), 0)

            self.assertIn(
                "https://api.turso.tech/v1/organizations/dezren39/databases/other-db/auth/tokens",
                calls[0][1],
            )
            self.assertEqual(
                calls[1][1],
                "https://other-db-dezren39.aws-us-east-1.turso.io/v2/pipeline",
            )

    def test_unaccounted_argument_fails_before_file_or_network_io(self):
        with tempfile.TemporaryDirectory() as directory:
            env = {"HOME": directory}
            with (
                patch.dict(os.environ, env, clear=True),
                patch.object(
                    sys,
                    "argv",
                    [
                        "turso-exec.py",
                        "fleet-queue",
                        "/missing/query.sql",
                        "--unexpected",
                    ],
                ),
                patch(
                    "builtins.open", side_effect=AssertionError("opened before parse")
                ),
                patch.object(
                    Path, "read_text", side_effect=AssertionError("read before parse")
                ),
                patch.object(TURSO_EXEC, "req") as request,
                patch("subprocess.run") as subprocess_run,
                contextlib.redirect_stderr(io.StringIO()),
            ):
                with self.assertRaises(SystemExit) as raised:
                    self.assertEqual(TURSO_EXEC.main(), 0)

            self.assertEqual(raised.exception.code, 2)
            request.assert_not_called()
            subprocess_run.assert_not_called()


class TursoExecValidationTest(unittest.TestCase):
    def make_sql_file(self, directory):
        path = Path(directory) / "query.sql"
        path.write_text("SELECT 1\n", encoding="utf-8")
        settings = Path(directory) / ".config" / "turso" / "settings.json"
        settings.parent.mkdir(parents=True)
        settings.write_text(
            json.dumps({"token": "platform-token-for-test"}), encoding="utf-8"
        )
        return path

    @staticmethod
    def pipeline_reply():
        return TursoExecD1RouteTest.pipeline_reply()

    def test_unsuccessful_or_incomplete_pipeline_fails_without_disclosing_body(self):
        execute, close = json.loads(self.pipeline_reply())["results"]
        error = {"type": "error", "error": {"message": "sensitive-data"}}
        for status, body in [
            (502, "sensitive-data"),
            (200, "sensitive-data"),
            (200, "{}"),
            (200, '{"results": []}'),
            (200, json.dumps({"results": [execute, close]})),
            (200, json.dumps({"results": [execute, error, close]})),
            (200, json.dumps({"results": [execute, execute, error]})),
            (200, json.dumps({"results": [execute, None, close]})),
            (200, json.dumps({"results": [execute, close, execute]})),
        ]:
            out = io.StringIO()
            with (
                self.subTest(status=status, body=body),
                patch.object(
                    TURSO_EXEC, "read_statements", return_value=["SELECT 1", "SELECT 2"]
                ),
                patch.object(
                    TURSO_EXEC, "fleet_queue_query", return_value=(status, body)
                ) as query,
                contextlib.redirect_stdout(out),
                contextlib.redirect_stderr(out),
            ):
                self.assertEqual(TURSO_EXEC.main(["fleet-queue", "query.sql"]), 1)
            query.assert_called_once()
            self.assertNotIn("sensitive-data", out.getvalue())
            self.assertNotIn("ok affected=", out.getvalue())

    def test_missing_extra_and_malformed_arguments_fail_before_io(self):
        invalid = [
            [],
            ["other-db"],
            ["other-db", "query.sql", "extra"],
            ["--unknown", "other-db", "query.sql"],
            ["other-db", "--unknown"],
        ]
        for argv in invalid:
            with (
                self.subTest(argv=argv),
                patch.object(TURSO_EXEC, "read_statements") as read_sql,
                patch.object(TURSO_EXEC, "legacy_turso_query") as turso_query,
                patch.object(TURSO_EXEC, "fleet_queue_query") as queue_query,
                contextlib.redirect_stderr(io.StringIO()),
            ):
                with self.assertRaises(SystemExit) as raised:
                    TURSO_EXEC.main(argv)
                self.assertEqual(raised.exception.code, 2)
                read_sql.assert_not_called()
                turso_query.assert_not_called()
                queue_query.assert_not_called()

    def test_unreadable_sql_fails_before_credentials_or_network(self):
        with (
            patch.object(Path, "read_text", side_effect=OSError("query unavailable")),
            patch.object(TURSO_EXEC, "req") as request,
            patch("subprocess.run") as subprocess_run,
            contextlib.redirect_stderr(io.StringIO()),
        ):
            self.assertEqual(TURSO_EXEC.main(["other-db", "missing.sql"]), 1)
            request.assert_not_called()
            subprocess_run.assert_not_called()

    def test_valid_sql_is_read_before_credentials_and_network(self):
        with tempfile.TemporaryDirectory() as directory:
            sql_file = self.make_sql_file(directory)
            events = []
            original_read_text = Path.read_text

            def recording_read_text(path, *args, **kwargs):
                if str(path) == str(sql_file):
                    events.append("sql")
                elif str(path).endswith(".config/turso/settings.json"):
                    events.append("credentials")
                return original_read_text(path, *args, **kwargs)

            def fake_req(method, url, token, body=None, **kwargs):
                events.append("network")
                if "/auth/tokens" in url:
                    return 200, json.dumps({"jwt": "legacy-database-token"})
                return 200, self.pipeline_reply()

            with (
                patch.dict(os.environ, {"HOME": directory}, clear=True),
                patch.object(Path, "read_text", recording_read_text),
                patch.object(TURSO_EXEC, "req", side_effect=fake_req),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                self.assertEqual(TURSO_EXEC.main(["other-db", str(sql_file)]), 0)

            self.assertEqual(events, ["sql", "credentials", "network", "network"])


if __name__ == "__main__":
    unittest.main(verbosity=2)
