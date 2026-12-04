#!/usr/bin/env python3
"""Cold-store automatic release wiring contract.

Oracle: U6 / #18339 requires cold-store-rehydrator main changes to run its
source tests/build, then call the shared exact-commit staged release gate and
record the deployed SHA. Manual rollback remains available through the
existing shared workflow.
"""

import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SHARED = ROOT / ".github" / "workflows" / "cf-worker-versions-release.yml"
AUTO = ROOT / ".github" / "workflows" / "cold-store-rehydrator-deploy.yml"


class ColdStoreAutoReleaseContractTest(unittest.TestCase):
    def test_shared_release_workflow_is_callable_with_named_inputs(self):
        shared = SHARED.read_text()
        self.assertIn("workflow_call:", shared)
        self.assertIn("worker:\n        description:", shared)
        self.assertIn("        required: true\n        type: string", shared)
        self.assertIn(
            "inputs.worker || (github.event_name == 'push' && 'fleet-hosted')", shared
        )
        self.assertIn(
            "inputs.operation || (github.event_name == 'push' && 'deploy')", shared
        )
        self.assertIn("cold-store-rehydrator)", shared)
        self.assertIn('build="npm test && npm run build"', shared)
        self.assertIn(
            'version_url="https://cold-store-rehydrator.developing-today.workers.dev/version"',
            shared,
        )
        self.assertIn("sudo apt-get install -y zstd", shared)
        self.assertIn("record_workflow:", shared)
        self.assertIn(
            "inputs.record_workflow || 'cf-worker-versions-release.yml'", shared
        )

    def test_main_push_wrapper_is_worker_scoped_and_records_through_shared_gate(self):
        auto = AUTO.read_text()
        self.assertIn("branches: [main]", auto)
        self.assertIn('"pkgs/cold-store-reaper/worker/**"', auto)
        self.assertIn('".github/workflows/cold-store-rehydrator-deploy.yml"', auto)
        self.assertIn("./.github/workflows/cf-worker-versions-release.yml", auto)
        self.assertIn("worker: cold-store-rehydrator", auto)
        self.assertIn("operation: deploy", auto)
        self.assertIn("record_workflow: cold-store-rehydrator-deploy.yml", auto)
        self.assertIn("secrets: inherit", auto)

    def test_shared_manual_rollback_surface_and_pm_boundary_remain(self):
        shared = SHARED.read_text()
        self.assertIn("workflow_dispatch:", shared)
        self.assertIn("- rollback", shared)
        self.assertIn("pm-dispatch-hosted)", shared)
        self.assertIn("#14107", shared)


if __name__ == "__main__":
    unittest.main(verbosity=2)
