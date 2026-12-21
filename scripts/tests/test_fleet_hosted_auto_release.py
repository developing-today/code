#!/usr/bin/env python3
"""Release-trigger contract for the non-PM fleet-hosted Worker.

Oracle: #18339 requires fleet-hosted to build from repository source and
use the existing exact-commit staged release on main pushes, without making
the shared workflow's PM dispatch path an automatic push deployment.

The automatic trigger lives in the worker-scoped wrapper
(fleet-hosted-deploy.yml), the shape every other shared-workflow Worker
uses; the shared workflow itself is dispatch/call-only. Asserting the
trigger against the shared file after the wrapper move broke every hosted
automatic-deploy run sharing the release gate step (#25943, #25944).
"""

import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github" / "workflows" / "cf-worker-versions-release.yml"
WRAPPER = ROOT / ".github" / "workflows" / "fleet-hosted-deploy.yml"


class FleetHostedAutoReleaseContractTest(unittest.TestCase):
    def test_push_trigger_is_main_only_and_scoped_to_fleet_hosted(self):
        wrapper = WRAPPER.read_text()
        self.assertIn(
            'on:\n  push:\n    branches: [main]\n    paths:\n      - "pkgs/fleet/hosted-worker/**"',
            wrapper,
        )
        self.assertIn(
            "uses: ./.github/workflows/cf-worker-versions-release.yml", wrapper
        )
        self.assertIn("worker: fleet-hosted", wrapper)
        self.assertIn("operation: deploy", wrapper)
        self.assertIn("record_workflow: fleet-hosted-deploy.yml", wrapper)
        self.assertIn("secrets: inherit", wrapper)

    def test_push_maps_to_fleet_hosted_deploy_and_commit_record(self):
        workflow = WORKFLOW.read_text()
        self.assertIn(
            "inputs.worker || (github.event_name == 'push' && 'fleet-hosted')", workflow
        )
        self.assertIn(
            "inputs.operation || (github.event_name == 'push' && 'deploy')", workflow
        )
        self.assertIn(
            "github.event_name == 'push' || inputs.operation == 'deploy'", workflow
        )
        self.assertIn(
            'dir="pkgs/fleet/hosted-worker"; build="npm run typecheck && npm test"',
            workflow,
        )
        self.assertIn("cf-worker-version-release.sh", workflow)
        self.assertIn(
            'version_url="https://fleet-hosted.developing-today.workers.dev/version"',
            workflow,
        )

    def test_manual_rollback_and_pm_dispatch_remain_available_only_by_dispatch(self):
        workflow = WORKFLOW.read_text()
        self.assertIn("workflow_dispatch:", workflow)
        self.assertIn("- pm-dispatch-hosted", workflow)
        self.assertIn("- rollback", workflow)
        self.assertIn("inputs.worker != 'pm-dispatch-hosted'", workflow)


if __name__ == "__main__":
    unittest.main(verbosity=2)
