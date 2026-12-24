#!/usr/bin/env python3
"""Fleet conductor hosted automatic release wiring contract.

Oracle: U6 / #14134 requires each production Worker to route main source
changes through the shared build, health gate, promotion, and SHA record.
"""

import json
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
WORKERS = json.loads((ROOT / "pm-stack/platform/workers.json").read_text())
WRAPPER = ROOT / ".github/workflows/fleet-conductor-hosted-deploy.yml"


class FleetConductorAutoReleaseContractTest(unittest.TestCase):
    def test_worker_uses_its_scoped_main_push_wrapper(self):
        worker = next(
            item
            for item in WORKERS["workers"]
            if item["name"] == "fleet-conductor-hosted"
        )
        self.assertEqual(worker["state"], "in service")
        self.assertEqual(worker["deploy"], "actions")
        self.assertEqual(worker["workflow"], "fleet-conductor-hosted-deploy.yml")
        self.assertIn(
            "Main pushes touching pkgs/fleet/conductor-hosted", worker["next"]
        )
        self.assertIn("health gate", worker["next"])
        self.assertIn("manual version-id rollback", worker["next"])

    def test_wrapper_routes_source_changes_through_the_shared_release_gate(self):
        self.assertTrue(
            WRAPPER.is_file(), "worker-scoped automatic release wrapper is missing"
        )
        wrapper = WRAPPER.read_text()
        self.assertIn("branches: [main]", wrapper)
        self.assertIn('"pkgs/fleet/conductor-hosted/**"', wrapper)
        self.assertIn('".github/workflows/fleet-conductor-hosted-deploy.yml"', wrapper)
        self.assertIn(
            "uses: ./.github/workflows/cf-worker-versions-release.yml", wrapper
        )
        self.assertIn("worker: fleet-conductor-hosted", wrapper)
        self.assertIn("operation: deploy", wrapper)
        self.assertIn("record_workflow: fleet-conductor-hosted-deploy.yml", wrapper)
        self.assertIn("secrets: inherit", wrapper)


if __name__ == "__main__":
    unittest.main(verbosity=2)
