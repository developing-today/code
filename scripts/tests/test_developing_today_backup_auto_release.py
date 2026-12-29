#!/usr/bin/env python3
"""developing-today-backup automatic release wiring contract.

Oracle: U6 / #18339 requires the backup Worker to upload a commit-stamped
candidate with its existing runtime secrets, stage at 0%, verify exact
deployed-commit equality, then promote and record the release.
"""

import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SHARED = ROOT / ".github" / "workflows" / "cf-worker-versions-release.yml"
AUTO = ROOT / ".github" / "workflows" / "developing-today-backup-deploy.yml"
HELPER = ROOT / ".github" / "scripts" / "cf-worker-version-release.sh"
CONFIG = ROOT / "infra" / "github-backup" / "worker" / "cloudflare.config.ts"


class DevelopingTodayBackupAutoReleaseContractTest(unittest.TestCase):
    def test_main_push_wrapper_calls_the_shared_gate_and_records_the_worker(self):
        auto = AUTO.read_text()
        self.assertIn("branches: [main]", auto)
        self.assertIn('"infra/github-backup/worker/**"', auto)
        self.assertIn('".github/scripts/cf-worker-version-release.sh"', auto)
        self.assertIn('".github/workflows/cf-worker-versions-release.yml"', auto)
        self.assertIn('".github/workflows/developing-today-backup-deploy.yml"', auto)
        self.assertIn("uses: ./.github/workflows/cf-worker-versions-release.yml", auto)
        self.assertIn("worker: developing-today-backup", auto)
        self.assertIn("operation: deploy", auto)
        self.assertIn("record_workflow: developing-today-backup-deploy.yml", auto)
        self.assertIn("secrets: inherit", auto)

    def test_shared_gate_runs_tests_and_preserves_required_runtime_bindings(self):
        shared = SHARED.read_text()
        helper = HELPER.read_text()
        self.assertIn('dir="infra/github-backup/worker"; build="npm test"', shared)
        self.assertIn(
            'health_url="https://developing-today-backup.developing-today.workers.dev/health"',
            shared,
        )
        self.assertIn(
            'version_url="https://developing-today-backup.developing-today.workers.dev/version"',
            shared,
        )
        self.assertIn(
            "BACKUP_WORKER_BEARER: ${{ secrets.BACKUP_WORKER_BEARER }}", shared
        )
        self.assertIn(
            "BACKUP_WEBHOOK_SECRET: ${{ secrets.BACKUP_WEBHOOK_SECRET }}", shared
        )
        self.assertIn("DRAIN_BEARER: process.env.BACKUP_WORKER_BEARER", shared)
        self.assertIn(
            "GITHUB_WEBHOOK_SECRET: process.env.BACKUP_WEBHOOK_SECRET", shared
        )
        self.assertIn("--secrets-file", helper)
        self.assertIn("--version-checker", shared)
        self.assertIn('--var "VERSION:$commit"', helper)

    def test_backup_row_releases_through_the_cf_driver(self):
        # #35124: this Worker flipped to the cf driver. Its row selects
        # cf, the shared step passes --cf-bin to the same fail-closed
        # helper, and the VERSION var is stamped by the project config
        # (cf has no --var).
        shared = SHARED.read_text()
        helper = HELPER.read_text()
        config = CONFIG.read_text()
        backup_row = shared.split("developing-today-backup)", 1)[1].split(";;", 1)[0]
        self.assertIn('driver="cf"', backup_row)
        self.assertIn('--cf-bin "$CF_BIN"', shared)
        self.assertIn("--cf-bin", helper)
        self.assertIn(
            'VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown")', config
        )

    def test_shared_workflow_keeps_manual_rollback_surface(self):
        shared = SHARED.read_text()
        self.assertIn("workflow_dispatch:", shared)
        self.assertIn("- developing-today-backup", shared)
        self.assertIn("- rollback", shared)
        self.assertIn("version_id:", shared)


if __name__ == "__main__":
    unittest.main(verbosity=2)
