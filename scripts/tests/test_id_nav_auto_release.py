#!/usr/bin/env python3
"""id-nav automatic release wiring contract.

Oracle: #32882 / #34996 requires the main SHA to be tested, uploaded
with the door-provisioned ID_NAV_SERVICE_TOKEN and the SNAPSHOTS R2
binding checked, health-gated on /version at 0%, then promoted and
recorded only after equality — with an explicit first-deploy bootstrap
path, because the shared release script handles an existing deployment
only.
"""

import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github" / "workflows" / "id-nav-auto-release.yml"
CHECKER = ROOT / "pkgs" / "id" / "nav-worker" / "release-version.mjs"
PACKAGE = ROOT / "pkgs" / "id" / "nav-worker" / "package.json"
WRANGLER = ROOT / "pkgs" / "id" / "nav-worker" / "wrangler.toml"
WORKERS_JSON = ROOT / "pm-stack" / "platform" / "workers.json"


class IdNavAutoReleaseContractTest(unittest.TestCase):
    def test_main_push_runs_worker_checks_and_shared_commit_gate(self):
        workflow = WORKFLOW.read_text()
        package = PACKAGE.read_text()
        self.assertIn('"pkgs/id/nav-worker/**"', workflow)
        self.assertIn('".github/scripts/cf-worker-version-release.sh"', workflow)
        self.assertIn("environment: mcpx-production", workflow)
        self.assertIn("npm run typecheck", workflow)
        self.assertIn("npm test", workflow)
        self.assertIn("--worker id-nav", workflow)
        self.assertIn('--commit "$GITHUB_SHA"', workflow)
        self.assertIn('--secrets-file "$secrets_file"', workflow)
        self.assertIn("--version-checker", workflow)
        self.assertIn("id-nav.developing-today.workers.dev/version", workflow)
        self.assertIn('"test": "vitest run"', package)
        self.assertIn("workflow_dispatch:", workflow)
        self.assertIn("options: [deploy, bootstrap, rollback]", workflow)
        self.assertIn("confirm_action:", workflow)
        self.assertIn("node release-version.mjs verify-version", workflow)
        self.assertIn("restore prior id-nav deployment", workflow)

    def test_token_comes_from_the_door_and_is_required(self):
        workflow = WORKFLOW.read_text()
        self.assertIn("name=mcpx.id-nav-service-token", workflow)
        self.assertIn("audience=fleet-secrets-turso-admin", workflow)
        self.assertIn("refusing to release an id-nav version", workflow)
        # A one-name lookup answers in the door's single-entry shape
        # ({name, found, value}); the extraction must read that shape
        # as well as the entries list, or a granted, found token still
        # extracts as empty (the first bootstrap runs' failure).
        self.assertIn("elif .found == true", workflow)

    def test_bucket_step_runs_r2_under_the_door_cf_token(self):
        workflow = WORKFLOW.read_text()
        # The staged CLOUDFLARE_API_TOKEN is Workers-scoped and cannot
        # see R2 (run 52434639284 died on bucket create with a
        # Cloudflare authentication error), so the bucket-ensure must
        # fetch the door-granted account token and run the R2
        # commands under it — never under the staged token directly.
        self.assertIn("name=cloudflare.api-token-account-wide", workflow)
        self.assertIn('bucket_token="$CLOUDFLARE_API_TOKEN"', workflow)
        self.assertIn(
            'CLOUDFLARE_API_TOKEN="$bucket_token" "$WRANGLER_BIN" r2 bucket list',
            workflow,
        )
        self.assertIn(
            'CLOUDFLARE_API_TOKEN="$bucket_token" "$WRANGLER_BIN" r2 bucket create id-nav-snapshots',
            workflow,
        )

    def test_bootstrap_is_explicit_and_first_deploy_only(self):
        workflow = WORKFLOW.read_text()
        self.assertIn('"$WRANGLER_BIN" deploy', workflow)
        self.assertIn('--var "VERSION:$GITHUB_SHA"', workflow)
        self.assertIn("bootstrap is first-deploy only", workflow)
        self.assertIn("r2 bucket create id-nav-snapshots", workflow)

    def test_version_checker_requires_the_token_and_the_snapshot_bucket(self):
        checker = CHECKER.read_text()
        self.assertIn("ID_NAV_SERVICE_TOKEN", checker)
        self.assertIn("SNAPSHOTS", checker)
        self.assertIn("id-nav-snapshots", checker)
        wrangler = WRANGLER.read_text()
        self.assertIn('bucket_name = "id-nav-snapshots"', wrangler)
        self.assertIn('binding = "SNAPSHOTS"', wrangler)

    def test_deploy_is_recorded_for_id_nav(self):
        workflow = WORKFLOW.read_text()
        self.assertIn("deployed_commit", workflow)
        self.assertIn("record-worker-deploy.sh", workflow)
        self.assertIn("WORKER: id-nav", workflow)
        self.assertIn('"name": "id-nav"', WORKERS_JSON.read_text())


if __name__ == "__main__":
    unittest.main(verbosity=2)
