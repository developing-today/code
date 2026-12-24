#!/usr/bin/env python3
"""Voice Line automatic release workflow contract.

Oracle: a main push for the in-service Worker must upload an immutable
candidate, wait at the protected promotion environment, and gate promotion
on that candidate's exact source SHA before it receives 100% traffic.
"""

import json
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
WORKERS = json.loads((ROOT / "pm-stack/platform/workers.json").read_text())
WORKFLOW = ROOT / ".github/workflows/voice-line-worker-deploy.yml"
PROMOTER = ROOT / "pm-stack/voice-line-worker/scripts/promote-version.mjs"


class VoiceLineAutoReleaseContractTest(unittest.TestCase):
    def test_worker_uses_a_scoped_main_push_release_workflow(self):
        worker = next(
            item for item in WORKERS["workers"] if item["name"] == "voice-line"
        )
        self.assertEqual(worker["state"], "in service")
        self.assertEqual(worker["deploy"], "actions")
        self.assertEqual(worker["workflow"], WORKFLOW.name)

        workflow = WORKFLOW.read_text()
        self.assertRegex(workflow, r"(?m)^  push:\s*$")
        self.assertIn("branches: [main]", workflow)
        self.assertIn('"pm-stack/voice-line-worker/**"', workflow)
        self.assertRegex(workflow, r"(?m)^  workflow_dispatch:\s*$")

    def test_main_push_promotes_only_after_the_candidate_health_and_version_gate(self):
        workflow = WORKFLOW.read_text()
        self.assertRegex(
            workflow,
            r"(?ms)^  promote:\n(?:(?!^  [A-Za-z0-9_-]+:\n).)*?needs:\s*upload",
        )
        self.assertRegex(
            workflow,
            r"(?ms)^  promote:\n(?:(?!^  [A-Za-z0-9_-]+:\n).)*?environment:\s*voice-line-worker-production",
        )
        self.assertRegex(
            workflow,
            r"(?ms)^  record:\n(?:(?!^  [A-Za-z0-9_-]+:\n).)*?record-worker-deploy\.sh",
        )

        promoter = PROMOTER.read_text()
        self.assertIn("verifyVersionHealth", promoter)
        self.assertLess(
            promoter.index("await verifyVersionHealth({ baseUrl:"),
            promoter.index("const promoted = parseCfJson"),
        )
        self.assertIn("CANDIDATE_SOURCE_SHA", promoter)


if __name__ == "__main__":
    unittest.main(verbosity=2)
