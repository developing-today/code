import importlib.util
import re
import unittest
from pathlib import Path


WORKER = Path(__file__).parents[1]
SCRIPT_PATH = WORKER / "scripts" / "prune-ci-events.py"
SOURCE_PATH = WORKER / "src" / "index.ts"


def load_pruner():
    spec = importlib.util.spec_from_file_location("prune_ci_events", SCRIPT_PATH)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class RetentionContractTest(unittest.TestCase):
    def test_manual_prune_uses_the_worker_90_day_sql(self):
        # Oracle: CI_EVENTS_RETENTION_DELETE is the SQL the scheduled Worker executes.
        source = SOURCE_PATH.read_text()
        match = re.search(r'CI_EVENTS_RETENTION_DELETE\s*=\s*"([^"]+)"', source)
        self.assertIsNotNone(match, "scheduled retention SQL export is missing")
        expected = match.group(1).removeprefix("DELETE FROM ci_events WHERE ")

        self.assertEqual(load_pruner().retention_where_clause(90), expected)


if __name__ == "__main__":
    unittest.main()
