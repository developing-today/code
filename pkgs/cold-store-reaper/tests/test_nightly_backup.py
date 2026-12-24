#!/usr/bin/env python3
"""Tests for scripts/nightly-backup.sh — no network, stub binaries.

Run:  python3 -m unittest discover -s pkgs/cold-store-reaper/tests -v
  or: python3 pkgs/cold-store-reaper/tests/test_nightly_backup.py

Step isolation: one failing step must not starve the steps after it
(the 2026-10-27 run lost prune-backups, sync-manifest, and status to a
failed Turso export). The script still exits non-zero at the END so
the cron reports the failure loudly, and guarded skips (no Turso
token) are not failures. Stubs arrive via the COLD_STORE_BIN,
EXPORT_D1_GATEWAY_BIN and EXPORT_TURSO_BIN seams.

Durable run log (#13115): the run's merged stdout+stderr is tee'd to
$COLD_STORE_HOME/logs/nightly-<timestamp>.log so a failed night names
its failing step from the file alone (the systemd journal retained no
entries for the 2026-11-22 run). The exit code stays the run's own.
"""

import os
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "scripts" / "nightly-backup.sh"

STUB_COLD_STORE = r"""#!/usr/bin/env bash
printf '%s\n' "$*" >> "${STUB_CAPTURE_DIR:?}/cold-store.log"
case "$1" in
  status) echo "stub status summary: objects 0 cold" ;;
esac
if [[ "${STUB_FAIL_STEP:-}" == "$1" ]]; then
  echo "stub cold-store: forced failure of $1" >&2
  exit 3
fi
exit 0
"""

STUB_EXPORT_TURSO = r"""#!/usr/bin/env bash
printf '%s\n' "export-turso" >> "${STUB_CAPTURE_DIR:?}/cold-store.log"
if [[ "${STUB_FAIL_STEP:-}" == "export-turso" ]]; then
  echo "stub export-turso: forced failure" >&2
  exit 1
fi
echo "turso export: all 0 database(s) filed"
exit 0
"""

STUB_EXPORT_D1_GATEWAY = r"""#!/usr/bin/env bash
printf '%s\n' "export-d1-gateway" >> "${STUB_CAPTURE_DIR:?}/cold-store.log"
if [[ "${STUB_FAIL_STEP:-}" == "export-d1-gateway" ]]; then
  echo "stub export-d1-gateway: forced failure" >&2
  exit 1
fi
echo "d1 gateway export: all 1 database(s) filed"
exit 0
"""


class TestNightlyBackup(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        self.capture = root / "capture"
        self.capture.mkdir()
        stubbin = root / "bin"
        stubbin.mkdir()
        cold = stubbin / "cold-store"
        cold.write_text(STUB_COLD_STORE)
        cold.chmod(cold.stat().st_mode | stat.S_IEXEC)
        turso = stubbin / "export-turso"
        turso.write_text(STUB_EXPORT_TURSO)
        turso.chmod(turso.stat().st_mode | stat.S_IEXEC)
        d1_gateway = stubbin / "export-d1-gateway"
        d1_gateway.write_text(STUB_EXPORT_D1_GATEWAY)
        d1_gateway.chmod(d1_gateway.stat().st_mode | stat.S_IEXEC)
        self.env = {
            **os.environ,
            "STUB_CAPTURE_DIR": str(self.capture),
            "CLOUDFLARE_API_TOKEN": "fake-cf-token",
            "R2_ACCESS_KEY_ID": "fake-r2-id",
            "R2_SECRET_ACCESS_KEY": "fake-r2-secret",
            "COLD_STORE_BIN": str(cold),
            "EXPORT_D1_GATEWAY_BIN": str(d1_gateway),
            "EXPORT_TURSO_BIN": str(turso),
            "COLD_STORE_HOME": str(root / "cold-store-home"),
        }

    def tearDown(self):
        self.tmp.cleanup()

    def run_script(self, env=None, args=()):
        return subprocess.run(
            ["bash", str(SCRIPT), *args],
            env=env or self.env,
            capture_output=True,
            text=True,
            timeout=60,
        )

    def calls(self):
        log = self.capture / "cold-store.log"
        return log.read_text().splitlines() if log.exists() else []

    def test_arguments_are_rejected_before_logging_or_backup_steps(self):
        for arg in ("--unexpected", "stray"):
            with self.subTest(arg=arg):
                result = self.run_script(args=(arg,))
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn(arg, result.stderr)
                self.assertIn("usage: takes no arguments", result.stderr)
                self.assertEqual(self.calls(), [])
                self.assertFalse((Path(self.env["COLD_STORE_HOME"]) / "logs").exists())

    def test_failing_first_step_does_not_starve_later_steps(self):
        env = {**self.env, "STUB_FAIL_STEP": "backup-d1"}
        result = self.run_script(env=env)
        # loud failure: non-zero exit, the failed step is named. Since
        # #13115 the run's stdout and stderr merge into one chronological
        # stream (the durable run log's shape), so the FAILED lines are
        # asserted on stdout.
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("step backup-d1: FAILED (exit 3)", result.stdout)
        self.assertIn("FAILED steps: backup-d1", result.stdout)
        # but every later step still ran, in order
        self.assertEqual(
            self.calls(),
            [
                "backup-d1",
                "export-d1-gateway",
                "export-turso",
                "prune-backups --apply",
                "sync-manifest",
                "status",
            ],
        )
        # and the status summary still printed
        self.assertIn("stub status summary", result.stdout)
        self.assertIn("step status: ok", result.stdout)

    def test_all_steps_ok_exits_zero(self):
        result = self.run_script()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("nightly-backup: all steps ok", result.stdout)
        self.assertIn("step prune-backups: ok", result.stdout)
        self.assertIn("step sync-manifest: ok", result.stdout)

    def test_failing_d1_gateway_export_does_not_starve_later_steps(self):
        env = {**self.env, "STUB_FAIL_STEP": "export-d1-gateway"}
        result = self.run_script(env=env)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("step export-d1-gateway: FAILED (exit 1)", result.stdout)
        self.assertIn("FAILED steps: export-d1-gateway", result.stdout)
        self.assertEqual(
            self.calls(),
            [
                "backup-d1",
                "export-d1-gateway",
                "export-turso",
                "prune-backups --apply",
                "sync-manifest",
                "status",
            ],
        )

    def test_long_status_output_still_ok_and_truncated(self):
        # Regression: status printing >20 lines must not trip pipefail/SIGPIPE.
        # The verdict depends only on cold-store's own exit code; display is
        # still truncated to ~20 lines.
        cold = Path(self.env["COLD_STORE_BIN"])
        cold.write_text(
            r"""#!/usr/bin/env bash
printf '%s\n' "$*" >> "${STUB_CAPTURE_DIR:?}/cold-store.log"
case "$1" in
  status) for i in $(seq 1 300); do echo "stub status line $i"; done ;;
esac
if [[ "${STUB_FAIL_STEP:-}" == "$1" ]]; then
  echo "stub cold-store: forced failure of $1" >&2
  exit 3
fi
exit 0
"""
        )
        result = self.run_script()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("step status: ok", result.stdout)
        self.assertIn("stub status line 1", result.stdout)
        self.assertIn("stub status line 20", result.stdout)
        self.assertNotIn("stub status line 21", result.stdout)
        self.assertNotIn("stub status line 300", result.stdout)

    def test_run_log_is_durable_under_cold_store_home(self):
        # #13115: after the run, the failing step must be named by the
        # log file alone — no journal, no live probe.
        env = {**self.env, "STUB_FAIL_STEP": "backup-d1"}
        result = self.run_script(env=env)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("nightly-backup: durable run log:", result.stdout)
        log_dir = Path(self.env["COLD_STORE_HOME"]) / "logs"
        logs = sorted(p for p in log_dir.glob("nightly-*.log") if not p.is_symlink())
        self.assertEqual(len(logs), 1, [p.name for p in log_dir.iterdir()])
        text = logs[0].read_text()
        self.assertIn("step backup-d1: FAILED (exit 3)", text)
        self.assertIn("FAILED steps: backup-d1", text)
        self.assertIn("step status: ok", text)
        latest = log_dir / "nightly-latest.log"
        self.assertTrue(latest.is_symlink())
        self.assertEqual(latest.resolve(), logs[0])

    def test_uncreatable_log_dir_still_runs(self):
        # Logging must never break the backup: a COLD_STORE_HOME under
        # a regular file cannot be created, so the run falls back to
        # no log file, warns on stderr, and still does the work.
        blocker = Path(self.tmp.name) / "blocker"
        blocker.write_text("not a directory")
        env = {**self.env, "COLD_STORE_HOME": str(blocker / "home")}
        result = self.run_script(env=env)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("running without a durable run log", result.stderr)
        self.assertIn("nightly-backup: all steps ok", result.stdout)


if __name__ == "__main__":
    unittest.main()
