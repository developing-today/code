import unittest
from repo_hygiene_census_guard import evaluate

OK = {
    "census_age_days": 1,
    "repos": [{"name": "code", "commits": 5, "verdict": "keep", "fresh_clone_mb": 10}],
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_stale(self):
        self.assertIn("census-stale", evaluate({**OK, "census_age_days": 999}))

    def test_verdict(self):
        self.assertIn(
            "missing-verdict:x", evaluate({"repos": [{"name": "x", "commits": 1}]})
        )

    def test_junk(self):
        self.assertIn(
            "junk-without-action:x",
            evaluate(
                {
                    "repos": [
                        {
                            "name": "x",
                            "commits": 1,
                            "verdict": "no-action",
                            "junk_classes": ["blobs"],
                        }
                    ]
                }
            ),
        )

    def test_fork(self):
        self.assertIn(
            "fork-upstream-counted-as-junk:x",
            evaluate(
                {
                    "repos": [
                        {
                            "name": "x",
                            "commits": 1,
                            "verdict": "keep",
                            "is_fork": True,
                            "counts_upstream_as_junk": True,
                        }
                    ]
                }
            ),
        )

    def test_large(self):
        self.assertIn(
            "large-repo-without-note:x",
            evaluate(
                {
                    "repos": [
                        {
                            "name": "x",
                            "commits": 1,
                            "verdict": "keep",
                            "fresh_clone_mb": 9999,
                        }
                    ]
                }
            ),
        )

    def test_unmeasured(self):
        self.assertIn(
            "commit-count-unmeasured:x",
            evaluate({"repos": [{"name": "x", "verdict": "keep"}]}),
        )

    def test_incomplete(self):
        self.assertIn("census-incomplete", evaluate({**OK, "expected_repos": 10}))


if __name__ == "__main__":
    unittest.main()
