"""Tests for scripts/export-d1-gateway.sh.

Oracle: restore each generated gzip archive into SQLite, require
integrity_check=ok, and verify the test marker row. The Wrangler stub also
asserts remote mode and the D1 Gateway Worker configuration.
"""

import gzip
import os
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / "pkgs/cold-store-reaper/scripts/export-d1-gateway.sh"
CONFIG = ROOT / "pkgs/d1-gateway/worker/wrangler.jsonc"

WRANGLER = r"""#!/usr/bin/env bash
set -eu
name="$3"
output=""
remote=0
config=0
while (($#)); do
  case "$1" in
    --output) output="$2"; shift 2 ;;
    --remote) remote=1; shift ;;
    --config) [[ "$2" == "${EXPECTED_CONFIG:?}" ]]; config=1; shift 2 ;;
    *) shift ;;
  esac
done
printf '%s remote=%s config=%s\n' "$name" "$remote" "$config" >> "${STUB_CAPTURE_DIR:?}/wrangler.log"
if [[ "${STUB_FAIL_DATABASE:-}" == "$name" ]]; then
  echo "stub Wrangler: forced failure of $name" >&2
  exit 1
fi
[[ "$remote" == 1 && "$config" == 1 && -n "$output" ]]
printf "CREATE TABLE snapshot_marker (store TEXT NOT NULL);\nINSERT INTO snapshot_marker VALUES ('%s');\n" "$name" > "$output"
"""

COLD_STORE = r"""#!/usr/bin/env bash
set -eu
[[ "$1" == put-backup && "$2" == d1 ]]
mkdir -p "${STUB_CAPTURE_DIR:?}/archives"
cp "$3" "${STUB_CAPTURE_DIR}/archives/$(basename "$3")"
basename "$3" >> "${STUB_CAPTURE_DIR}/cold-store.log"
"""


class TestExportD1Gateway(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        self.capture = root / "capture"
        self.capture.mkdir()
        self.bin = root / "bin"
        self.bin.mkdir()
        self.wrangler = self.bin / "wrangler"
        self.wrangler.write_text(WRANGLER)
        self.wrangler.chmod(self.wrangler.stat().st_mode | stat.S_IEXEC)
        self.cold_store = self.bin / "cold-store"
        self.cold_store.write_text(COLD_STORE)
        self.cold_store.chmod(self.cold_store.stat().st_mode | stat.S_IEXEC)
        self.env = {
            **os.environ,
            "PATH": f"{self.bin}:{os.environ.get('PATH', '')}",
            "WRANGLER_BIN": str(self.wrangler),
            "COLD_STORE_BIN": str(self.cold_store),
            "D1_GATEWAY_CONFIG": str(CONFIG),
            "STUB_CAPTURE_DIR": str(self.capture),
            "EXPECTED_CONFIG": str(CONFIG),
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

    def test_remote_gateway_databases_are_uploaded_as_restorable_d1_archives(self):
        result = self.run_script()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            (self.capture / "wrangler.log").read_text().splitlines(),
            ["fleet-platform remote=1 config=1"],
        )
        self.assertEqual(
            len((self.capture / "cold-store.log").read_text().splitlines()), 1
        )
        archives = sorted((self.capture / "archives").glob("*.db.gz"))
        self.assertEqual(len(archives), 1)
        for archive in archives:
            self.assertEqual(
                archive.read_bytes()[4:8],
                b"\x00\x00\x00\x00",
                f"{archive.name}: gzip header mtime must be zeroed (gzip -n)",
            )
            with gzip.open(archive, "rb") as stream:
                image = stream.read()
            restored = self.capture / f"{archive.stem}.db"
            restored.write_bytes(image)
            check = subprocess.run(
                ["sqlite3", "-readonly", str(restored), "PRAGMA integrity_check;"],
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertEqual(check.stdout.strip(), "ok")
            row = subprocess.run(
                [
                    "sqlite3",
                    "-readonly",
                    str(restored),
                    "SELECT store FROM snapshot_marker;",
                ],
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertEqual(row.stdout.strip(), "fleet-platform")

    def test_failed_export_does_not_upload_a_backup(self):
        env = {**self.env, "STUB_FAIL_DATABASE": "fleet-platform"}
        result = self.run_script(env=env)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("fleet-platform", result.stderr)
        self.assertEqual(
            (self.capture / "wrangler.log").read_text().splitlines(),
            ["fleet-platform remote=1 config=1"],
        )
        self.assertFalse((self.capture / "archives").exists())

    def test_arguments_are_rejected_before_any_export_or_upload(self):
        result = self.run_script(args=("--unexpected",))
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("usage: takes no arguments", result.stderr)
        self.assertFalse((self.capture / "wrangler.log").exists())
        self.assertFalse((self.capture / "cold-store.log").exists())


if __name__ == "__main__":
    unittest.main()
