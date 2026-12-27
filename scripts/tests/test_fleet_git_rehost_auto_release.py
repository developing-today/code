#!/usr/bin/env python3
"""Fleet Git rehost automatic release wiring contract.

Oracle: #18339 requires the Worker source to publish through the shared
staged exact-commit gate on main pushes, while the independent publisher
continues to refresh the R2 pack and refs objects.
"""

import json
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SHARED = ROOT / ".github" / "workflows" / "cf-worker-versions-release.yml"
AUTO = ROOT / ".github" / "workflows" / "fleet-git-rehost-deploy.yml"
PUBLISHER = ROOT / "infra" / "github-backup" / "systemd" / "run-rehost.sh"
HOSTED_PUBLISHER = ROOT / ".github" / "workflows" / "github-backup-hosted-publisher.yml"
PACKAGE = ROOT / "infra" / "github-backup" / "rehost" / "worker" / "package.json"
DEPLOY_SCRIPT = ROOT / "infra" / "github-backup" / "rehost" / "worker" / "deploy.sh"
README = ROOT / "infra" / "github-backup" / "rehost" / "README.md"
RUNBOOK = ROOT / "infra" / "github-backup" / "docs" / "RUNBOOK.md"


class FleetGitRehostAutoReleaseContractTest(unittest.TestCase):
    def test_push_wrapper_scopes_to_worker_and_uses_shared_release(self):
        auto = AUTO.read_text()
        self.assertIn("branches: [main]", auto)
        self.assertIn('"infra/github-backup/rehost/worker/**"', auto)
        self.assertIn('".github/workflows/fleet-git-rehost-deploy.yml"', auto)
        self.assertIn("uses: ./.github/workflows/cf-worker-versions-release.yml", auto)
        self.assertIn("worker: fleet-git-rehost", auto)
        self.assertIn("operation: deploy", auto)
        self.assertIn("record_workflow: fleet-git-rehost-deploy.yml", auto)
        self.assertIn("secrets: inherit", auto)

    def test_shared_release_runs_worker_tests_and_exact_version_gate(self):
        shared = SHARED.read_text()
        package = json.loads(PACKAGE.read_text())
        self.assertIn("workflow_call:", shared)
        self.assertIn(
            'fleet-git-rehost)\n              dir="infra/github-backup/rehost/worker"; build="npm test"',
            shared,
        )
        self.assertIn('version_url="https://git.security.cab/version"', shared)
        self.assertIn("cf-worker-version-release.sh", shared)
        self.assertEqual(package["scripts"]["test"], "node --test test/*.test.mjs")

    def test_backup_publisher_remains_separate_from_worker_deployment(self):
        self.assertIn("rehost_publish_all.py", PUBLISHER.read_text())
        self.assertIn(
            "rehost_publish_all.py --bucket fleet-git-rehost",
            HOSTED_PUBLISHER.read_text(),
        )
        auto = AUTO.read_text()
        self.assertNotIn('"infra/github-backup/bin/**"', auto)

    def test_legacy_direct_deploy_command_fails_before_vault_or_wrangler(self):
        source = DEPLOY_SCRIPT.read_text()
        guard = source.split("set -euo pipefail", 1)[0]
        self.assertIn("Direct Worker deployment is disabled", guard)
        self.assertIn(".github/workflows/fleet-git-rehost-deploy.yml", guard)
        self.assertIn("worker/deploy.sh --dry-run", README.read_text())
        self.assertIn(
            "Worker code releases automatically from main", RUNBOOK.read_text()
        )


if __name__ == "__main__":
    unittest.main(verbosity=2)
