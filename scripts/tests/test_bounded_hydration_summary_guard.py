import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bounded_hydration_summary_guard import evaluate

OK = {
    "sources_fetched": ["queue", "issues", "prs", "comments", "reviews", "checks"],
    "fetch_bound": 500,
    "truncated_sources": [],
    "truncation_marked": True,
    "partial": False,
    "reported_complete": True,
    "summary_sections": ["queue"],
    "summary_links": ["#q"],
    "summary_targets": ["#q"],
    "fetched_at": "t",
    "presented_fresh": True,
    "entity_ids": ["a", "b"],
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_0(self):
        self.assertIn(
            "required-source-missing",
            evaluate(dict(OK, **{"sources_fetched": ["queue"]})),
        )

    def test_1(self):
        self.assertIn("unbounded-fetch", evaluate(dict(OK, **{"fetch_bound": 0})))

    def test_2(self):
        self.assertIn(
            "truncation-unmarked",
            evaluate(
                dict(OK, **{"truncated_sources": ["prs"], "truncation_marked": False})
            ),
        )

    def test_3(self):
        self.assertIn("partial-as-complete", evaluate(dict(OK, **{"partial": True})))

    def test_4(self):
        self.assertIn(
            "summary-not-navigable", evaluate(dict(OK, **{"summary_sections": []}))
        )

    def test_5(self):
        self.assertIn(
            "summary-link-unresolved", evaluate(dict(OK, **{"summary_links": ["#x"]}))
        )

    def test_6(self):
        self.assertIn(
            "freshness-unknown-as-fresh", evaluate(dict(OK, **{"fetched_at": None}))
        )

    def test_7(self):
        self.assertIn(
            "duplicate-entity", evaluate(dict(OK, **{"entity_ids": ["a", "a"]}))
        )


if __name__ == "__main__":
    unittest.main()
