#!/usr/bin/env python3
"""PKARR U6 automatic release workflow contract.

Oracle: every main source merge uploads the exact source version, verifies
the candidate commit at 0% through the shared gate, and promotes only after
health checks; the manual receipt-based release remains a recovery path.
"""

import json
from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[2]


class PkarrAutoReleaseContract(unittest.TestCase):
    def test_main_release_uses_exact_candidate_gate_and_registry(self):
        workflow = (
            ROOT / ".github/workflows/pkarr-worker-auto-release.yml"
        ).read_text()
        helper = (ROOT / ".github/scripts/cf-worker-version-release.sh").read_text()
        manual = (ROOT / ".github/workflows/pkarr-worker-deploy.yml").read_text()
        registry = json.loads((ROOT / "pm-stack/platform/workers.json").read_text())

        self.assertIn("branches: [main]", workflow)
        self.assertIn('"pkgs/pkarr-worker/**"', workflow)
        self.assertIn("environment: pkarr-worker-auto-production", workflow)
        self.assertIn('CLOUDFLARE_CI_OVERRIDE_WORKER_NAME: ""', workflow)
        self.assertIn("group: pkarr-worker-production", workflow)
        self.assertIn("PKARR_WORKER_CLOUDFLARE_API_TOKEN", workflow)
        self.assertIn("cf -q workers versions create", workflow)
        self.assertIn("--worker pkarr --prebuilt --dry-run", workflow)
        self.assertIn(
            ".cloudflare/output/v1/workers/default/worker.config.json", workflow
        )
        self.assertIn("WRANGLER_OUTPUT_FILE_PATH", workflow)
        self.assertIn("gha-publish.mjs upload-id", workflow)
        self.assertIn('--version-id "$version_id"', workflow)
        self.assertIn(
            "--health-url https://pkarr.developing-today.workers.dev/version", workflow
        )
        self.assertIn("node --test gha-publish.test.mjs", workflow)
        # #35124 cluster A: the shared driver runs through the cf
        # already installed in the release copy, never a wrangler
        # wrapper. The workflow's own cf upload stays: it passes the
        # exact prebuilt candidate to the driver via --version-id.
        self.assertIn('cf_bin="$release/node_modules/.bin/cf"', workflow)
        self.assertIn('--cf-bin "$cf_bin"', workflow)
        self.assertNotIn("--wrangler-bin", workflow)
        self.assertNotIn("wrangler@", workflow)
        self.assertNotIn("node_modules/wrangler", workflow)
        self.assertNotIn("node_modules/wrangler", manual)
        toolchain = json.loads(
            (ROOT / "pkgs/pkarr-worker/gha-toolchain/package.json").read_text()
        )
        self.assertIn(
            f'test "$(./node_modules/.bin/cf --version)" = {toolchain["devDependencies"]["cf"]}',
            workflow,
        )
        self.assertIn(
            f'test "$(./node_modules/.bin/cf --version)" = {toolchain["devDependencies"]["cf"]}',
            manual,
        )
        self.assertIn("working-directory: .", workflow)
        self.assertIn("record-worker-deploy.sh", workflow)
        self.assertIn("Cloudflare-Workers-Version-Overrides", helper)
        self.assertIn("workflow_dispatch:", manual)
        self.assertNotIn("wrangler deploy", workflow)
        pkarr = next(
            worker for worker in registry["workers"] if worker["name"] == "pkarr"
        )
        self.assertEqual(pkarr["deploy"], "actions")
        self.assertEqual(pkarr["workflow"], "pkarr-worker-auto-release.yml")


if __name__ == "__main__":
    unittest.main()
