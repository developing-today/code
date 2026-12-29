"""Oracle: the manifest drill downloads only manifest SQL, never another D1 store.

Run the real shell script against an isolated cold-store and comparator stub.
Generated mixed listings model the invariant that unrelated archives cannot
change the selected manifest. No network or production credentials are used.
"""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "scripts/restore-drill.sh"
MANIFEST = "d1-20261214T120000Z-cold-store-manifest-export.sql"


class RestoreDrillBackupSelection(unittest.TestCase):
    def run_drill(self, names):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            scripts = root / "scripts"
            scripts.mkdir()
            shutil.copyfile(SCRIPT, scripts / SCRIPT.name)
            (scripts / "drill_compare.py").write_text(
                "import pathlib, sys\n"
                "assert pathlib.Path(sys.argv[1]).read_text() == 'manifest SQL'\n"
            )
            (root / "listing").write_text("\n".join(names) + "\n")
            cold_store = root / "cold-store"
            cold_store.write_text(
                "#!/usr/bin/env bash\nset -eu\n"
                'case "$1" in\n'
                'list-backups) cat "${FIXTURE}/listing" ;;\n'
                'get-backup) printf "%s" "$3" > "${FIXTURE}/selected"; '
                'printf "manifest SQL" > "$4" ;;\n'
                "*) exit 2 ;;\nesac\n"
            )
            cold_store.chmod(0o755)
            result = subprocess.run(
                ["bash", str(scripts / SCRIPT.name)],
                env={
                    **os.environ,
                    "FIXTURE": str(root),
                    "COLD_STORE_HOME": str(root),
                    "REHYDRATOR_API_KEY": "stub",
                    "CLOUDFLARE_API_TOKEN": "stub",
                },
                capture_output=True,
                text=True,
                timeout=10,
            )
            selected = root / "selected"
            return result, selected.read_text() if selected.exists() else None

    def test_unrelated_newer_archives_never_change_manifest_selection(self):
        for suffix in (
            "fleet-platform.db.gz",
            "other-export.sql",
            "cold-store-manifest-export.sql.gz",
            "cold-store-manifest-export.sql.extra",
        ):
            with self.subTest(suffix=suffix):
                result, selected = self.run_drill(
                    [
                        f"d1-20261214T120001Z-{suffix}",
                        MANIFEST,
                        "d1-20261213T120000Z-cold-store-manifest-export.sql",
                    ]
                )
                self.assertEqual(selected, MANIFEST, result.stdout + result.stderr)
                self.assertIn(f"DRILL PASS: d1 backup {MANIFEST}", result.stdout)

    def test_cli_listing_columns_preserve_exact_manifest_name(self):
        result, selected = self.run_drill(
            [
                "2026-12-14T12:00:01Z  d1  12.0 MB  "
                "d1-20261214T120001Z-fleet-platform.db.gz  (gateway-id)",
                f"2026-12-14T12:00:00Z  d1  1.0 MB  {MANIFEST}  (manifest-id)",
            ]
        )
        self.assertEqual(selected, MANIFEST, result.stdout + result.stderr)

    def test_no_manifest_does_not_download_another_database(self):
        for names in ([], ["d1-20261214T120001Z-fleet-platform.db.gz"]):
            with self.subTest(names=names):
                result, selected = self.run_drill(names)
                self.assertIsNone(selected, result.stdout + result.stderr)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("no manifest SQL backup found in Drive", result.stdout)


if __name__ == "__main__":
    unittest.main()
