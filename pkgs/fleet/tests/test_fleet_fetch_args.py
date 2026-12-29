"""Oracle: invalid fleet-fetch arguments stop before any external side effect."""

import contextlib
import importlib.util
import io
from pathlib import Path
import sys
import unittest
from unittest.mock import patch


SCRIPT = Path(__file__).resolve().parents[1] / "fleet-fetch.py"
SPEC = importlib.util.spec_from_file_location("fleet_fetch", SCRIPT)
FLEET_FETCH = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(FLEET_FETCH)


class FleetFetchArgumentsTest(unittest.TestCase):
    def test_unexpected_arguments_fail_before_fetch_database_or_log_io(self):
        for argument in ("--unexpected", "unexpected"):
            with self.subTest(argument=argument):
                with (
                    patch.object(sys, "argv", ["fleet-fetch.py", argument]),
                    patch.object(FLEET_FETCH, "fetch_repo") as fetch_repo,
                    patch.object(FLEET_FETCH, "write_sql") as write_sql,
                    patch.object(FLEET_FETCH, "turso_events_append") as append_event,
                    patch.object(FLEET_FETCH.os, "makedirs") as makedirs,
                    patch("builtins.open") as open_file,
                    contextlib.redirect_stderr(io.StringIO()),
                ):
                    with self.assertRaises(SystemExit) as raised:
                        FLEET_FETCH.main()

                self.assertEqual(raised.exception.code, 2)
                fetch_repo.assert_not_called()
                write_sql.assert_not_called()
                append_event.assert_not_called()
                makedirs.assert_not_called()
                open_file.assert_not_called()

    def test_no_arguments_preserve_successful_exit_semantics(self):
        snapshot = {"open_pr_count": 1, "open_issue_count": 2, "head_sha": "abc123"}
        with (
            patch.object(sys, "argv", ["fleet-fetch.py"]),
            patch.object(FLEET_FETCH, "fetch_repo", return_value=(snapshot, [])),
            patch.object(FLEET_FETCH, "snapshot_statements", return_value=["SELECT 1"]),
            patch.object(FLEET_FETCH, "now_iso", return_value="now"),
            patch.object(
                FLEET_FETCH,
                "write_sql",
                return_value=[{}, {"rows": [[{"type": "text", "value": "now"}]]}],
            ),
            patch.object(FLEET_FETCH, "turso_events_append"),
            patch.object(FLEET_FETCH.os, "makedirs"),
            patch("builtins.open"),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            self.assertEqual(FLEET_FETCH.main(), 0)


if __name__ == "__main__":
    unittest.main(verbosity=2)
