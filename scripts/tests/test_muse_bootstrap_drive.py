"""Test explicitly selected Drive restore with no network or live repositories."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

BOOTSTRAP = Path(__file__).resolve().parents[1] / "muse" / "bootstrap.sh"


class DriveRestore(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        root = Path(self.tmp.name)
        self.home = root / "home"
        tools = self.home / ".local/share/muse-bootstrap/bin"
        tools.mkdir(parents=True)
        config = root / "rclone.conf"
        config.touch(mode=0o600)
        self.log = root / "calls"
        self.env = dict(
            os.environ,
            HOME=str(self.home),
            BWS_ACCESS_TOKEN="fake-token",
            HATCH_BACKUP_BACKEND="drive",
            HATCH_BACKUP_DRIVE_ROOT="Cloud/hatch/muse",
            HATCH_BACKUP_RCLONE_CONFIG=str(config),
            TEST_LOG=str(self.log),
        )
        fixture = [
            {"key": f"restic.sandbox-{scope}-password", "value": f"test-{scope}"}
            for scope in ("config", "home")
        ]
        helpers = {
            "rclone": "exit 0",
            "bws": "printf '%s\\n' '" + json.dumps(fixture) + "'",
            "restic": r"""
set -eu
case "$RESTIC_REPOSITORY" in
  rclone:hatch-drive:Cloud/hatch/muse/restic-sandbox-config)
    test "$RESTIC_PASSWORD" = test-config
    snap='/home/hatch/.config' ;;
  rclone:hatch-drive:Cloud/hatch/muse/restic-sandbox-home)
    test "$RESTIC_PASSWORD" = test-home
    snap='/home/hatch/tools' ;;
  *) exit 90 ;;
esac
printf '%s %s\n' "$1" "$snap" >>"$TEST_LOG"
if [ "$1" = snapshots ]; then
  if [ "${TEST_EMPTY_HOME:-0}" = 1 ] && [ "$snap" = /home/hatch/tools ]; then
    printf '[]\n'
  else
    printf '[{"paths":["%s"],"time":"2026-12-27T05:00:00Z","short_id":"321"}]\n' "$snap"
  fi
elif [ "$1" = restore ]; then
  if [ "${TEST_FAIL_HOME:-0}" = 1 ] && [ "$snap" = /home/hatch/tools ]; then exit 5; fi
else
  exit 91
fi
""",
        }
        for name, body in helpers.items():
            file = tools / name
            file.write_text("#!/bin/bash\n" + body + "\n")
            file.chmod(0o700)

    def run_restore(self, **env):
        return subprocess.run(
            ["bash", str(BOOTSTRAP), "--only", "restore"],
            env=self.env | env,
            capture_output=True,
            text=True,
            timeout=20,
        )

    def test_drive_restores_both_repos_without_r2_secrets(self):
        result = self.run_restore()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("restore /home/hatch/.config", self.log.read_text())
        self.assertIn("restore /home/hatch/tools", self.log.read_text())

    def test_empty_home_rejected_before_any_restore(self):
        result = self.run_restore(TEST_EMPTY_HOME="1")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("no readable home snapshot", result.stderr)
        self.assertNotIn("restore ", self.log.read_text())
        self.assertFalse((self.home / "restore").exists())

    def test_failed_home_restore_is_not_a_success(self):
        result = self.run_restore(TEST_FAIL_HOME="1")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("incomplete restore", result.stderr)


if __name__ == "__main__":
    unittest.main()
