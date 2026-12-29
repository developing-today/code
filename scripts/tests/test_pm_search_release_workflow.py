"""Contract tests for the PM search door deployment path.

Oracle: the Platform roster names a live Worker and its deployment workflow;
the wrapper watches that Worker and routes releases through the shared staged
version gate, which checks health and the exact deployed source revision.
"""

import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKERS = json.loads((ROOT / "pm-stack/platform/workers.json").read_text())
SHARED = (ROOT / ".github/workflows/cf-worker-versions-release.yml").read_text()
WRAPPER_PATH = ROOT / ".github/workflows/pm-search-door-deploy.yml"
WORKER_SOURCE = (ROOT / "pkgs/pm-search/worker/src/worker.js").read_text()


class PmSearchReleaseWorkflowTest(unittest.TestCase):
    def test_live_worker_is_listed_with_its_actions_release(self):
        worker = next(
            item for item in WORKERS["workers"] if item["name"] == "pm-search-door"
        )
        self.assertEqual(worker["state"], "in service")
        self.assertEqual(worker["deploy"], "actions")
        self.assertEqual(worker["workflow"], "pm-search-door-deploy.yml")
        self.assertEqual(worker["path"], "pkgs/pm-search/worker")
        self.assertEqual(
            worker["address"], "https://pm-search-door.developing-today.workers.dev"
        )

    def test_main_push_wrapper_calls_shared_release_gate(self):
        wrapper = WRAPPER_PATH.read_text()
        self.assertIn("branches: [main]", wrapper)
        self.assertIn('"pkgs/pm-search/worker/**"', wrapper)
        self.assertIn('".github/workflows/pm-search-door-deploy.yml"', wrapper)
        self.assertIn("workflow_dispatch", wrapper)
        self.assertIn(
            "uses: ./.github/workflows/cf-worker-versions-release.yml", wrapper
        )
        self.assertIn("worker: pm-search-door", wrapper)
        self.assertIn("operation: deploy", wrapper)
        self.assertIn("record_workflow: pm-search-door-deploy.yml", wrapper)
        self.assertIn("secrets: inherit", wrapper)
        self.assertNotIn('"pm-stack/platform/workers.json"', wrapper)

    def test_shared_release_builds_and_checks_the_search_worker(self):
        self.assertIn("- pm-search-door", SHARED)
        self.assertIn("pm-search-door)", SHARED)
        self.assertIn('dir="pkgs/pm-search/worker"', SHARED)
        self.assertIn('build="bun test && ./node_modules/.bin/cf build"', SHARED)
        self.assertIn(
            'version_url="https://pm-search-door.developing-today.workers.dev/version"; driver="cf"',
            SHARED,
        )
        self.assertIn(
            "https://pm-search-door.developing-today.workers.dev/health", SHARED
        )
        self.assertIn("health_marker='\"ok\":true'", SHARED)
        self.assertIn(
            "https://pm-search-door.developing-today.workers.dev/version", SHARED
        )
        self.assertIn(
            "return env.VERSION || env.CF_VERSION_METADATA?.id ||", WORKER_SOURCE
        )
        self.assertTrue((ROOT / "pkgs/pm-search/worker/test/version.test.js").is_file())


if __name__ == "__main__":
    unittest.main(verbosity=2)
