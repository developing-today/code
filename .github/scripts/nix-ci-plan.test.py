"""Oracle: skip only with complete proof of an unchanged or doc-only tree."""

import datetime as dt
from pathlib import Path
import runpy
import unittest


module = runpy.run_path(str(Path(__file__).with_name("nix-ci-plan.py")))
plan = module["plan"]
HEAD = "1" * 40
BASE = "2" * 40
NOW = dt.datetime(2026, 12, 31, tzinfo=dt.timezone.utc)


class PlanTest(unittest.TestCase):
    def setUp(self):
        self.run = {
            "id": 7,
            "conclusion": "success",
            "head_sha": BASE,
            "created_at": "2026-12-30T00:00:00Z",
        }
        self.jobs = [{"name": n, "conclusion": "success"} for n in module["REQUIRED"]]
        self.diff = {
            "status": "ahead",
            "base_commit": {"sha": BASE},
            "merge_base_commit": {"sha": BASE},
            "files": [{"filename": "doc/example.md", "status": "modified"}],
        }

    def read(self, path):
        if path.startswith("actions/workflows/"):
            return {"workflow_runs": [self.run]}
        if path.startswith("actions/runs/7/"):
            return {"jobs": self.jobs}
        self.assertEqual(path, f"compare/{BASE}...{HEAD}")
        return self.diff

    def selected(self):
        return plan("schedule", HEAD, NOW, self.read)[0]

    def test_backstops_require_no_history(self):
        for event, now in (
            ("workflow_dispatch", NOW),
            ("schedule", NOW + dt.timedelta(days=3)),
        ):
            self.assertTrue(plan(event, HEAD, now, self.fail)[0])

    def test_unchanged_and_docs_only(self):
        self.assertFalse(self.selected())
        self.run["head_sha"] = HEAD
        self.assertFalse(self.selected())
        self.jobs[0]["conclusion"] = "skipped"
        self.assertTrue(self.selected())

    def test_latest_failure_retries(self):
        self.run["conclusion"] = "failure"
        self.assertTrue(self.selected())

    def test_stale_history_and_truncation(self):
        self.run["created_at"] = "2026-12-24T00:00:00Z"
        self.assertTrue(self.selected())
        self.setUp()
        self.diff["files"] *= 300
        self.assertTrue(self.selected())
        self.diff["files"] = []
        self.assertTrue(self.selected())

    def test_divergence_and_rename(self):
        self.diff["status"] = "diverged"
        self.assertTrue(self.selected())
        self.diff["status"] = "ahead"
        row = self.diff["files"][0]
        row["status"] = "renamed"
        self.assertTrue(self.selected())
        row["previous_filename"] = "nixos/home/actions.nix"
        self.assertTrue(self.selected())
        row["previous_filename"] = "doc/other.md"
        self.assertFalse(self.selected())
        row["filename"] = "pkgs/example/README.md"
        self.assertTrue(self.selected())


if __name__ == "__main__":
    unittest.main()
