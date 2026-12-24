#!/usr/bin/env python3
"""Drive Door automatic release wiring contract.

Oracle: U6 / #14134 requires production Workers to follow a main-push
build, health-gate, promote path that records the deployed source SHA.
"""

import json
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
WORKERS = json.loads((ROOT / "pm-stack/platform/workers.json").read_text())
WRAPPER = ROOT / ".github/workflows/drive-door-deploy.yml"


class DriveDoorAutoReleaseContractTest(unittest.TestCase):
    def test_in_service_worker_uses_its_main_push_wrapper(self):
        worker = next(
            item for item in WORKERS["workers"] if item["name"] == "drive-door"
        )
        self.assertEqual(worker["state"], "in service")
        self.assertEqual(worker["deploy"], "actions")
        self.assertEqual(worker["workflow"], "drive-door-deploy.yml")

    def test_wrapper_routes_source_changes_through_the_shared_release_gate(self):
        wrapper = WRAPPER.read_text()
        self.assertIn("branches: [main]", wrapper)
        self.assertIn('"pkgs/fleet/drive-door/**"', wrapper)
        self.assertIn('".github/workflows/drive-door-deploy.yml"', wrapper)
        self.assertIn(
            "uses: ./.github/workflows/cf-worker-versions-release.yml", wrapper
        )
        self.assertIn("worker: drive-door", wrapper)
        self.assertIn("operation: deploy", wrapper)
        self.assertIn("record_workflow: drive-door-deploy.yml", wrapper)
        self.assertIn("secrets: inherit", wrapper)


if __name__ == "__main__":
    unittest.main(verbosity=2)
