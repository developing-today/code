#!/usr/bin/env python3
"""id-nav automatic release wiring contract.

Oracle: #32882 / #34996 requires the main SHA to be tested, uploaded
with the door-provisioned ID_NAV_SERVICE_TOKEN and the SNAPSHOTS R2
binding checked, health-gated on /version at 0%, then promoted and
recorded only after equality — with an explicit first-deploy bootstrap
path, because the shared release script handles an existing deployment
only.
"""

import json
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
            'CLOUDFLARE_API_TOKEN="$bucket_token" "$CF_BIN" r2 buckets list',
            workflow,
        )
        self.assertIn(
            'CLOUDFLARE_API_TOKEN="$bucket_token" "$CF_BIN" r2 buckets create --name id-nav-snapshots',
            workflow,
        )

    def test_bootstrap_is_explicit_and_first_deploy_only(self):
        workflow = WORKFLOW.read_text()
        self.assertIn('"$CF_BIN" deploy', workflow)
        # cf has no --var: cloudflare.config.ts stamps VERSION from
        # GITHUB_SHA, so no --var may survive in the workflow.
        self.assertNotIn("--var", workflow)
        self.assertIn("bootstrap is first-deploy only", workflow)
        self.assertIn("r2 buckets create --name id-nav-snapshots", workflow)

    def test_release_and_rollback_run_through_the_cf_driver(self):
        # Oracle: #35124 cluster A — the bespoke id-nav release
        # converts to the cf driver exactly like the proven
        # developing-today-backup canary: CF_BIN from the Worker's own
        # cf pin, --cf-bin to the shared driver, and the rollback legs
        # through cf workers versions/deployments commands. No wrangler
        # wiring survives in the workflow (the wrangler devDependency
        # itself retires later, with cluster F supply).
        workflow = WORKFLOW.read_text()
        self.assertIn("CF_BIN=$PWD/node_modules/.bin/cf", workflow)
        self.assertIn('--cf-bin "$CF_BIN"', workflow)
        self.assertIn(
            '"$CF_BIN" workers versions get "$VERSION_ID" --worker id-nav',
            workflow,
        )
        self.assertIn(
            '"$CF_BIN" workers deployments list --worker id-nav',
            workflow,
        )
        self.assertIn("workers deployments create --worker id-nav", workflow)
        self.assertNotIn("wrangler", workflow)
        self.assertNotIn("WRANGLER", workflow)

    def test_cf_config_mirrors_wrangler_toml_and_stamps_version(self):
        # Oracle: #35124 cluster A — cf reads cloudflare.config.ts,
        # not wrangler.toml: the config must name the same Worker,
        # stamp VERSION from GITHUB_SHA (cf has no --var), and bind
        # SNAPSHOTS to the same R2 bucket, and the Worker must pin
        # the cf CLI that accepts --worker on versions get.
        config = (
            ROOT / "pkgs" / "id" / "nav-worker" / "cloudflare.config.ts"
        ).read_text()
        self.assertIn('name: "id-nav"', config)
        self.assertIn(
            'VERSION: bindings.text(process.env.GITHUB_SHA ?? "unknown")', config
        )
        self.assertIn('SNAPSHOTS: bindings.r2({ name: "id-nav-snapshots" })', config)

    def test_cf_is_exactly_pinned_to_the_installed_lock_entry(self):
        # Oracle: npm ci must install the exact CLI exercised by release-cli.test.ts.
        pin = json.loads(PACKAGE.read_text())["devDependencies"]["cf"]
        packages = json.loads(PACKAGE.with_name("package-lock.json").read_text())[
            "packages"
        ]
        self.assertRegex(pin, r"^[0-9]+\.[0-9]+\.[0-9]+$")
        self.assertEqual(packages[""]["devDependencies"]["cf"], pin)
        self.assertEqual(packages["node_modules/cf"]["version"], pin)
        self.assertTrue(packages["node_modules/cf"]["integrity"])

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
