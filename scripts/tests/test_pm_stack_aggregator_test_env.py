"""The main PM-stack suite runs aggregator-backed tests in explicit fixture mode.

Oracle: the environment declared on the workflow step that runs the
health-hooks/provider-usage/watchdog/shared-schema suites includes both the
fixture source and the dev guard that permits it.
"""

import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github/workflows/pm-stack-tests.yml"
STEP_NAME = (
    "Test health-hooks, provider-usage, watchdog, restore-rehearsal, and shared-schema suites"
)


class AggregatorTestEnvironmentContractTest(unittest.TestCase):
    def test_affected_step_uses_fixture_source_with_dev_guard(self):
        workflow = WORKFLOW.read_text()
        start = workflow.index(f"      - name: {STEP_NAME}")
        next_step = workflow.find("\n      - name:", start + 1)
        step = workflow[start:next_step if next_step >= 0 else None]

        self.assertIn("        env:\n", step)
        self.assertIn("          PM_AGG_SOURCE: fixtures\n", step)
        self.assertIn('          PM_AGG_DEV: "1"\n', step)


if __name__ == "__main__":
    unittest.main(verbosity=2)
