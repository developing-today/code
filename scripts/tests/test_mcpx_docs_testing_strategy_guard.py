import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import copy, unittest
from mcpx_docs_testing_strategy_guard import audit_strategy

GOOD = {
    "ci_budget_minutes": 10,
    "agent_runs_all_tests": False,
    "test_selection": "changed+dependents",
    "features": [
        {
            "name": "daemon",
            "integration_tests": ["e2e"],
            "lifecycle_steps": ["start"],
            "docs": "book.md",
        }
    ],
    "docs": {"book": True, "agent_markdown": True},
    "flaky_quarantine_days": 7,
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit_strategy(copy.deepcopy(GOOD)), [])

    def test_budget_missing(self):
        g = copy.deepcopy(GOOD)
        g["ci_budget_minutes"] = None
        self.assertTrue(any("positive" in f for f in audit_strategy(g)))

    def test_budget_ceiling(self):
        g = copy.deepcopy(GOOD)
        g["ci_budget_minutes"] = 60
        self.assertTrue(any("ceiling" in f for f in audit_strategy(g)))

    def test_agent_all(self):
        g = copy.deepcopy(GOOD)
        g["agent_runs_all_tests"] = True
        self.assertTrue(any("select relevant" in f for f in audit_strategy(g)))

    def test_integration(self):
        g = copy.deepcopy(GOOD)
        g["features"][0]["integration_tests"] = []
        self.assertTrue(any("integration" in f for f in audit_strategy(g)))

    def test_docs_missing(self):
        g = copy.deepcopy(GOOD)
        g["features"][0]["docs"] = ""
        self.assertTrue(any("docs book" in f for f in audit_strategy(g)))

    def test_agent_markdown(self):
        g = copy.deepcopy(GOOD)
        g["docs"]["agent_markdown"] = False
        self.assertTrue(any("markdown" in f for f in audit_strategy(g)))

    def test_quarantine(self):
        g = copy.deepcopy(GOOD)
        g["flaky_quarantine_days"] = 90
        self.assertTrue(any("quarantine" in f for f in audit_strategy(g)))


if __name__ == "__main__":
    unittest.main()
