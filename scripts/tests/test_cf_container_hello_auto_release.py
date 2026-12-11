#!/usr/bin/env python3
"""cf-container-hello automatic release wiring contract.

Oracle: U6 / #18339 requires this Worker's source changes to run its
probe suite and then use the shared staged, exact-commit release gate.
"""

import json
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SHARED = ROOT / ".github" / "workflows" / "cf-worker-versions-release.yml"
AUTO = ROOT / ".github" / "workflows" / "cf-container-hello-deploy.yml"
PACKAGE = ROOT / "pkgs" / "cf-container-hello" / "package.json"


class CfContainerHelloAutoReleaseContractTest(unittest.TestCase):
    def test_main_push_wrapper_is_worker_scoped_and_calls_shared_gate(self):
        auto = AUTO.read_text()
        self.assertIn("branches: [main]", auto)
        self.assertIn('"pkgs/cf-container-hello/**"', auto)
        self.assertIn('".github/workflows/cf-container-hello-deploy.yml"', auto)
        self.assertIn("uses: ./.github/workflows/cf-worker-versions-release.yml", auto)
        self.assertIn("worker: cf-container-hello", auto)
        self.assertIn("operation: deploy", auto)
        self.assertIn("record_workflow: cf-container-hello-deploy.yml", auto)
        self.assertIn("secrets: inherit", auto)

    def test_shared_gate_runs_probe_suite_and_uses_public_health_and_version(self):
        shared = SHARED.read_text()
        package = json.loads(PACKAGE.read_text())
        self.assertIn("cf-container-hello)", shared)
        self.assertIn(
            'dir="pkgs/cf-container-hello"; build="python3 -m pip install -r ../lab-ops-hub/container/requirements.txt && npm test"',
            shared,
        )
        self.assertIn("Set up Python for cf-container-hello tests", shared)
        self.assertIn(
            'health_url="https://cf-container-hello.developing-today.workers.dev/worker-marker"',
            shared,
        )
        self.assertIn(
            'version_url="https://cf-container-hello.developing-today.workers.dev/version"',
            shared,
        )
        self.assertEqual(
            package["scripts"]["test"],
            'python3 -m unittest discover -s test -p "test_*.py"',
        )
        self.assertIn("cf-worker-version-release.sh", shared)
        self.assertIn(
            "python3 scripts/tests/test_cf_container_hello_auto_release.py", shared
        )

    def test_shared_fallback_wrangler_pin_clears_the_version_read_race_floor(self):
        # #18428: cf-container-hello pins no wrangler of its own, so the
        # shared workflow's fallback wrapper is the wrangler it releases
        # with. Wrangler before 4.166.0 fails `versions deploy` on the
        # first not-found read of a just-uploaded version
        # (cloudflare/workers-sdk #17081) — the staged release deploys
        # the candidate seconds after uploading it, so a wrapper pin
        # below the floor re-breaks the staging step.
        import re

        shared = SHARED.read_text()
        match = re.search(r"exec npx --yes wrangler@(\d+)\.(\d+)\.(\d+)", shared)
        self.assertIsNotNone(match, "fallback wrangler wrapper pin not found")
        pin = tuple(int(part) for part in match.groups())
        self.assertGreaterEqual(pin, (4, 166, 0))

    def test_shared_manual_dispatch_keeps_rollback_option(self):
        shared = SHARED.read_text()
        self.assertIn("workflow_dispatch:", shared)
        self.assertIn("- rollback", shared)
        self.assertIn("version_id:", shared)


if __name__ == "__main__":
    unittest.main(verbosity=2)
