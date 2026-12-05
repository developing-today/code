"""Contract tests for the PM notification Worker deployment path.

Oracle: `workers.json` says how a Worker is deployed; the named wrapper
must watch the Worker's source on main and call the shared, versioned
release gate with the matching worker id.
"""

import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKERS = json.loads((ROOT / "pm-stack/platform/workers.json").read_text())
SHARED = (ROOT / ".github/workflows/cf-worker-versions-release.yml").read_text()
WRAPPER_PATH = ROOT / ".github/workflows/pm-notify-deploy.yml"


class PmNotifyReleaseWorkflowTest(unittest.TestCase):
    def test_in_service_pm_notify_is_recorded_as_an_actions_deployment(self):
        worker = next(
            item for item in WORKERS["workers"] if item["name"] == "pm-notify"
        )
        self.assertEqual(worker["state"], "in service")
        self.assertEqual(worker["deploy"], "actions")
        self.assertEqual(worker["workflow"], "pm-notify-deploy.yml")
        self.assertEqual(
            worker["address"], "https://pm-notify.developing-today.workers.dev"
        )

    def test_main_push_wrapper_calls_the_shared_release_gate(self):
        wrapper = WRAPPER_PATH.read_text()
        self.assertIn("branches: [main]", wrapper)
        self.assertIn('"pm-stack/notify-relay/**"', wrapper)
        self.assertIn("workflow_dispatch", wrapper)
        self.assertIn(
            "uses: ./.github/workflows/cf-worker-versions-release.yml", wrapper
        )
        self.assertIn("worker: pm-notify", wrapper)
        self.assertIn("record_workflow: pm-notify-deploy.yml", wrapper)
        # The shared recorder pushes workers.json to main. Watching that
        # file would turn every deploy record into another deploy.
        self.assertNotIn('"pm-stack/platform/workers.json"', wrapper)

    def test_shared_gate_checks_status_and_exact_deployed_version(self):
        self.assertIn("- pm-notify", SHARED)
        self.assertIn("pm-notify)", SHARED)
        self.assertIn('dir="pm-stack/notify-relay"', SHARED)
        self.assertIn("https://pm-notify.developing-today.workers.dev/status", SHARED)
        self.assertIn("health_marker='\"pendingNotify\"'", SHARED)
        self.assertIn("https://pm-notify.developing-today.workers.dev/version", SHARED)
        self.assertIn(
            "python3 scripts/tests/test_pm_notify_release_workflow.py", SHARED
        )


if __name__ == "__main__":
    unittest.main()
