#!/usr/bin/env python3
"""Lab Ops Hub automatic Worker release contract.

Oracle: the main-push wrapper must call the shared exact-SHA staged release
for Worker-source changes, while Container image inputs stay outside that
trigger until their publication and rollout path is separately verified.
"""

from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[2]


class LabOpsHubAutoReleaseContract(unittest.TestCase):
    def test_worker_source_uses_shared_fail_closed_release_and_keeps_images_separate(
        self,
    ):
        wrapper = (ROOT / ".github/workflows/lab-ops-hub-deploy.yml").read_text()
        shared = (ROOT / ".github/workflows/cf-worker-versions-release.yml").read_text()
        registry = (ROOT / "pm-stack/platform/workers.json").read_text()

        self.assertIn("branches: [main]", wrapper)
        self.assertIn('"pkgs/lab-ops-hub/**"', wrapper)
        self.assertIn('"!pkgs/lab-ops-hub/container/**"', wrapper)
        self.assertIn('"!pkgs/lab-ops-hub/container-image.nix"', wrapper)
        self.assertIn('"!pkgs/lab-ops-hub/wrangler.jsonc"', wrapper)
        self.assertIn("worker: lab-ops-hub", wrapper)
        self.assertIn("record_workflow: lab-ops-hub-deploy.yml", wrapper)
        self.assertIn("lab-ops-hub)", shared)
        self.assertIn(
            'health_url="https://lab-ops-hub.developing-today.workers.dev/api/health"',
            shared,
        )
        self.assertIn(
            'version_url="https://lab-ops-hub.developing-today.workers.dev/version"',
            shared,
        )
        self.assertIn('"workflow": "lab-ops-hub-deploy.yml"', registry)


if __name__ == "__main__":
    unittest.main()
