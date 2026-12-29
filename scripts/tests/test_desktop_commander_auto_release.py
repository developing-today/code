#!/usr/bin/env python3
"""desktop-commander automatic release wiring contract.

Oracle: U6 / #18339 requires the main SHA to be tested, uploaded with the
existing secret bindings, checked against OAUTH_KV and /version at 0%, then
promoted and recorded only after equality.
"""

import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github" / "workflows" / "desktop-commander-auto-release.yml"
CHECKER = ROOT / "pkgs" / "desktop-commander" / "worker" / "release-version.mjs"
PACKAGE = ROOT / "pkgs" / "desktop-commander" / "worker" / "package.json"


class DesktopCommanderAutoReleaseContractTest(unittest.TestCase):
    def test_main_push_runs_worker_checks_and_shared_commit_gate(self):
        workflow = WORKFLOW.read_text()
        package = PACKAGE.read_text()
        self.assertIn('"pkgs/desktop-commander/worker/**"', workflow)
        self.assertIn('".github/scripts/cf-worker-version-release.sh"', workflow)
        self.assertIn("environment: desktop-commander-production", workflow)
        self.assertIn("npm run typecheck", workflow)
        self.assertIn("npm test", workflow)
        self.assertIn('--commit "$GITHUB_SHA"', workflow)
        self.assertIn('--secrets-file "$secrets_file"', workflow)
        self.assertIn("--version-checker", workflow)
        self.assertIn("commander.security.cab/version", workflow)
        self.assertIn('"test": "vitest run"', package)
        self.assertIn("workflow_dispatch:", workflow)
        self.assertIn("options: [deploy, rollback]", workflow)
        self.assertIn("confirm_action:", workflow)
        self.assertIn("node release-version.mjs verify-version", workflow)
        self.assertIn("restore prior desktop-commander deployment", workflow)

    def test_release_and_rollback_run_through_the_cf_driver(self):
        # Oracle: #35124 cluster A — the bespoke desktop-commander
        # release converts to the cf driver exactly like the proven
        # developing-today-backup canary: CF_BIN from the Worker's own
        # cf pin, --cf-bin to the shared driver, and the rollback legs
        # through cf workers versions/deployments commands. No wrangler
        # wiring survives in the workflow (the wrangler devDependency
        # itself retires later, with cluster F supply).
        workflow = WORKFLOW.read_text()
        self.assertIn("CF_BIN=$PWD/node_modules/.bin/cf", workflow)
        self.assertIn('--cf-bin "$CF_BIN"', workflow)
        self.assertIn(
            '"$CF_BIN" workers versions get "$VERSION_ID" --worker desktop-commander',
            workflow,
        )
        self.assertIn(
            '"$CF_BIN" workers deployments list --worker desktop-commander',
            workflow,
        )
        self.assertIn("workers deployments create --worker desktop-commander", workflow)
        self.assertNotIn("wrangler", workflow)
        self.assertNotIn("WRANGLER", workflow)

    def test_version_checker_requires_all_secrets_and_the_existing_oauth_kv(self):
        checker = CHECKER.read_text()
        for binding in (
            "ACCESS_CLIENT_ID",
            "ACCESS_CLIENT_SECRET",
            "MACHINE_BEARER",
            "OAUTH_KV",
        ):
            self.assertIn(binding, checker)
        self.assertIn("ea675d3c7d5b4f3b9f1cecae82e57d1b", checker)
        self.assertIn("deployed_commit", WORKFLOW.read_text())
        self.assertIn("record-worker-deploy.sh", WORKFLOW.read_text())


if __name__ == "__main__":
    unittest.main(verbosity=2)
