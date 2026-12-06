#!/usr/bin/env python3
"""Guard the dated #6581 retention evidence boundary.

Oracle: the receipt cites the inspected source artifacts and records
runtime export, retention, and restore as unverified unless a dated run
artifact proves them. This test performs no network or database access.
"""

from pathlib import Path
import unittest


DOC = Path(
    "doc/2026-12-06_6581_retention-evidence-audit/"
    "2026-12-06_6581_retention-evidence-audit.md"
)


class RetentionEvidenceAuditTests(unittest.TestCase):
    def test_receipt_cites_existing_source_and_run_artifacts(self):
        text = DOC.read_text()
        for path in (
            "pkgs/agent-backup/README.md",
            "pkgs/github-ci/worker/scripts/prune-ci-events.py",
            ".github/workflows/cold-store-reaper.yml",
            "pkgs/cold-store-reaper/scripts/turso-mesh-restore-verify.py",
        ):
            self.assertIn(path, text)
            self.assertTrue(Path(path).is_file(), path)
        self.assertIn("47541792211", text)

    def test_runtime_claims_stay_unverified(self):
        text = " ".join(DOC.read_text().lower().split())
        self.assertIn("runtime export completion is not established", text)
        self.assertIn("isolated restore result is not established", text)
        self.assertIn("no production database was queried", text)
        self.assertIn("no production backup or restore was run", text)


if __name__ == "__main__":
    unittest.main()
