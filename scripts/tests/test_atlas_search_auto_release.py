#!/usr/bin/env python3
"""Atlas programme Worker release contract.

Oracle: main source changes use the Atlas-owned cf Versions upload, shared
fail-closed 0% gate, and promotion path; the old 100% manual path cannot run
before the exact candidate commit passes its open /version health probe.
"""

from pathlib import Path
import json
import unittest


ROOT = Path(__file__).resolve().parents[2]


class AtlasAutoReleaseContract(unittest.TestCase):
    def test_atlas_workflow_uses_program_path_and_exact_sha_gate(self):
        workflow = (
            ROOT / ".github/workflows/atlas-search-worker-deploy.yml"
        ).read_text()
        worker_config = (
            ROOT / "pkgs/atlas-search/worker/cloudflare.config.ts"
        ).read_text()
        wrangler_config = (ROOT / "pkgs/atlas-search/worker/wrangler.toml").read_text()
        shared_gate = (
            ROOT / ".github/scripts/cf-worker-version-release.sh"
        ).read_text()
        deploy_recorder = (
            ROOT / "pkgs/atlas-search/worker/scripts/record-deploy.mjs"
        ).read_text()
        registry = json.loads((ROOT / "pm-stack/platform/workers.json").read_text())

        self.assertIn("branches: [main]", workflow)
        self.assertIn('"pkgs/atlas-search/worker/**"', workflow)
        self.assertIn("environment: atlas-search-production", workflow)
        self.assertIn("npm ci --no-audit --no-fund", workflow)
        self.assertIn("cf -q workers versions create", workflow)
        self.assertIn('WRANGLER_OUTPUT_FILE_PATH="$upload_output"', workflow)
        self.assertIn('--version-id "$version_id"', workflow)
        self.assertIn(
            "--health-url https://atlas-search.developing-today.workers.dev/version",
            workflow,
        )
        self.assertIn(
            "cf d1 migrations apply 38a3e95d-163b-49f9-abf4-eeea4cf77cbb", workflow
        )
        self.assertIn('--cf-bin "$PWD/node_modules/.bin/cf"', workflow)
        self.assertNotIn("--wrangler-bin", workflow)
        self.assertNotIn("node_modules/.bin/wrangler", workflow)
        self.assertIn("record-deploy.mjs", workflow)
        self.assertIn("atlas_versions", deploy_recorder)
        self.assertIn("scripts/record-deploy.check.mjs", workflow)
        atlas = next(
            worker for worker in registry["workers"] if worker["name"] == "atlas-search"
        )
        self.assertEqual(atlas["deploy"], "actions")
        self.assertEqual(atlas["workflow"], "atlas-search-worker-deploy.yml")
        self.assertIn("HOT_CACHE_DATABASE_ID", worker_config)
        self.assertIn("38a3e95d-163b-49f9-abf4-eeea4cf77cbb", worker_config)
        self.assertIn("38a3e95d-163b-49f9-abf4-eeea4cf77cbb", wrangler_config)
        self.assertIn("Cloudflare-Workers-Version-Overrides", shared_gate)
        self.assertIn("scripts/release-contract.check.mjs", workflow)
        self.assertNotIn("wrangler deploy", workflow)


if __name__ == "__main__":
    unittest.main()
