#!/usr/bin/env python3
"""Fail-closed argument and wiring contract for the d1-gateway U6 slice.

Oracle: U6 / design #14134 §3.4 — ordinary main-branch deploys call the
shared staged version helper, which leaves the old version at 100% until
/version reports the merge SHA. The d1 deploy entry point must reject
unaccounted arguments before checking credentials or performing effects.
The shared helper's success/failure fixture is tested separately by
scripts/tests/test_cf_worker_version_release.py.
"""

import os
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEPLOY = ROOT / "pkgs" / "d1-gateway" / "worker" / "deploy.sh"
WORKFLOW = ROOT / ".github" / "workflows" / "d1-gateway-deploy.yml"
VERSION_ID = "11111111-1111-4111-8111-111111111111"


class D1GatewayReleaseContractTest(unittest.TestCase):
    def run_deploy(self, *args):
        env = dict(os.environ)
        env.pop("CLOUDFLARE_API_TOKEN", None)
        env.pop("CLOUDFLARE_ACCOUNT_ID", None)
        env.pop("D1_GATEWAY_PKG", None)
        return subprocess.run(
            ["bash", str(DEPLOY), *args],
            cwd=ROOT,
            env=env,
            capture_output=True,
            text=True,
        )

    def test_unknown_argument_is_usage_error_before_secrets_or_effects(self):
        result = self.run_deploy("--unknown")
        self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
        self.assertIn("unexpected argument", result.stderr)
        self.assertNotIn("CLOUDFLARE_API_TOKEN is required", result.stderr)

    def test_stray_argument_after_rollback_id_is_rejected(self):
        result = self.run_deploy("--deploy-version", VERSION_ID, "--extra")
        self.assertEqual(result.returncode, 2, result.stdout + result.stderr)
        self.assertIn("unexpected argument", result.stderr)
        self.assertNotIn("CLOUDFLARE_API_TOKEN is required", result.stderr)

    def test_normal_deploy_uses_the_shared_staged_commit_gate(self):
        source = DEPLOY.read_text()
        self.assertIn("cf-worker-version-release.sh", source)
        self.assertIn("--worker d1-gateway", source)
        self.assertIn("/version", source)
        self.assertIn("GITHUB_OUTPUT", source)

    def test_main_push_workflow_runs_release_contract_before_deploy(self):
        workflow = WORKFLOW.read_text()
        self.assertIn('branches: [main]', workflow)
        test_step = workflow.index("python3 scripts/tests/test_d1_gateway_release.py")
        build_step = workflow.index("nix build .#d1Gateway .#d1GatewayDeploy")
        deploy_step = workflow.index("nix run .#d1-gateway-deploy")
        self.assertLess(test_step, deploy_step)
        self.assertLess(build_step, deploy_step)
        self.assertIn(".github/scripts/record-worker-deploy.sh", workflow)


if __name__ == "__main__":
    unittest.main(verbosity=2)
