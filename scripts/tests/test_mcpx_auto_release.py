#!/usr/bin/env python3
"""mcpx automatic release wiring contract.

Oracle: U6 / #18339 requires the main SHA to be tested, uploaded with the
existing secret bindings, checked against OAUTH_KV and /version at 0%, then
promoted and recorded only after equality.
"""

import tomllib
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github" / "workflows" / "mcpx-auto-release.yml"
CHECKER = ROOT / "pkgs" / "mcpx" / "worker" / "release-version.mjs"
PACKAGE = ROOT / "pkgs" / "mcpx" / "worker" / "package.json"


class McpxAutoReleaseContractTest(unittest.TestCase):
    def test_main_push_runs_worker_checks_and_shared_commit_gate(self):
        workflow = WORKFLOW.read_text()
        package = PACKAGE.read_text()
        self.assertIn('"pkgs/mcpx/worker/**"', workflow)
        self.assertIn('".github/scripts/cf-worker-version-release.sh"', workflow)
        self.assertIn("environment: mcpx-production", workflow)
        self.assertIn("npm run typecheck", workflow)
        self.assertIn("npm test", workflow)
        self.assertIn('--commit "$GITHUB_SHA"', workflow)
        self.assertIn('--secrets-file "$secrets_file"', workflow)
        self.assertIn("--version-checker", workflow)
        self.assertIn("mcpx.security.cab/version", workflow)
        self.assertIn('"test": "vitest run"', package)
        self.assertIn("workflow_dispatch:", workflow)
        self.assertIn("options: [deploy, rollback]", workflow)
        self.assertIn("confirm_action:", workflow)
        self.assertIn("node release-version.mjs verify-version", workflow)
        self.assertIn("restore prior mcpx deployment", workflow)

    def test_worker_public_route_policy_survives_observability_settings(self):
        config = tomllib.loads((ROOT / "pkgs/mcpx/worker/wrangler.toml").read_text())
        self.assertEqual(config["name"], "mcpx")
        self.assertIs(config["workers_dev"], False)
        self.assertIs(config["observability"]["enabled"], True)
        self.assertNotIn("workers_dev", config["observability"])

    def test_version_checker_requires_all_secrets_and_the_existing_oauth_kv(self):
        checker = CHECKER.read_text()
        for binding in (
            "ACCESS_CLIENT_ID",
            "ACCESS_CLIENT_SECRET",
            "MACHINE_BEARER",
            "OAUTH_KV",
        ):
            self.assertIn(binding, checker)
        self.assertIn("11eb93dc9fa24087ae57b12483dc6172", checker)
        self.assertIn("deployed_commit", WORKFLOW.read_text())
        self.assertIn("record-worker-deploy.sh", WORKFLOW.read_text())


if __name__ == "__main__":
    unittest.main(verbosity=2)
