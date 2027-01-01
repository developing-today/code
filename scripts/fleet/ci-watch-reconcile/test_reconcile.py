"""Tests for the ci-watch tracker reconcile probe (code#36621).

Every case is a decision-table row over the probe's one verdict point:
does a workflow's run history prove that the tracker's cited failure has
been superseded? The oracle in each test is the fleet's filing contract:
one open tracker per live breakage, so a tracker may be closed ONLY when
a later green default-branch run proves the breakage is gone.
"""

import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest
from typing import ClassVar

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "reconcile.py")


def load_module():
    spec = importlib.util.spec_from_file_location("ci_watch_reconcile", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


m = load_module()


def run(run_id, conclusion, created, workflow="id", branch="main", status="completed"):
    return {
        "databaseId": run_id,
        "workflowName": workflow,
        "conclusion": conclusion,
        "status": status,
        "headBranch": branch,
        "createdAt": created,
        "url": f"https://github.com/developing-today/code/actions/runs/{run_id}",
    }


def issue(number, title, labels=None, created="2026-12-30T13:51:33Z"):
    return {
        "number": number,
        "title": title,
        "createdAt": created,
        "labels": ["kind/bug", "source/ci-watch"] + (labels or []),
    }


class VerdictTests(unittest.TestCase):
    def verdict(self, title, runs, min_green=1, cited="from-runs"):
        if cited == "from-runs":
            cited_run = None
            match = m.ISSUE_TITLE.match(title)
            if match:
                run_id = int(match.group("run"))
                cited_run = next(
                    (r for r in runs if r.get("databaseId") == run_id), None
                )
        else:
            cited_run = cited
        return m.verdict_from_runs(
            issue(1, title), runs, branch="main", min_green=min_green, cited=cited_run
        )

    def test_green_run_after_failure_is_stale(self):
        title = "main CI failure: id (run 100)"
        runs = [
            run(200, "success", "2027-01-01T08:00:00Z"),
            run(100, "failure", "2026-12-30T12:00:00Z"),
        ]
        self.assertEqual(self.verdict(title, runs)["verdict"], "stale-green")

    def test_newest_later_run_still_failing_is_red(self):
        title = "main CI failure: id (run 100)"
        runs = [
            run(300, "failure", "2027-01-01T10:00:00Z"),
            run(200, "success", "2027-01-01T08:00:00Z"),
            run(100, "failure", "2026-12-30T12:00:00Z"),
        ]
        verdict = self.verdict(title, runs)
        self.assertEqual(verdict["verdict"], "still-red")
        self.assertIn("300", verdict["detail"])

    def test_cited_run_is_newest_is_never_closed(self):
        title = "main CI failure: id (run 300)"
        runs = [
            run(300, "failure", "2027-01-01T10:00:00Z"),
            run(200, "failure", "2027-01-01T08:00:00Z"),
        ]
        self.assertEqual(self.verdict(title, runs)["verdict"], "no-newer-run")

    def test_min_green_requires_consecutive_greens(self):
        title = "main CI failure: id (run 100)"
        runs = [
            run(300, "success", "2027-01-01T10:00:00Z"),
            run(250, "failure", "2027-01-01T09:00:00Z"),
            run(200, "success", "2027-01-01T08:00:00Z"),
            run(100, "failure", "2026-12-30T12:00:00Z"),
        ]
        self.assertEqual(self.verdict(title, runs, min_green=2)["verdict"], "still-red")
        self.assertEqual(
            self.verdict(title, runs, min_green=1)["verdict"], "stale-green"
        )

    def test_cited_run_outside_the_run_window_still_decides(self):
        # The cited run is fetched on its own, so a long history since
        # then does not turn a real recovery into a skipped verdict.
        title = "main CI failure: id (run 100)"
        cited = run(100, "failure", "2026-12-30T12:00:00Z")
        runs = [
            run(900 + i, "success", f"2027-01-01T{10 + i:02d}:00:00Z") for i in range(5)
        ]
        self.assertEqual(
            self.verdict(title, runs, cited=cited)["verdict"], "stale-green"
        )

    def test_unreadable_cited_run_is_never_closed(self):
        title = "main CI failure: id (run 100)"
        runs = [run(900, "success", "2027-01-01T10:00:00Z")]
        self.assertEqual(
            self.verdict(title, runs, cited=None)["verdict"], "unverified-name"
        )

    def test_dependabot_job_title_uses_dependabot_workflow_history(self):
        title = (
            "main CI failure: npm_and_yarn in /pkgs/id for ws - "
            "Update #1840454386 (run 52901493995)"
        )
        cited = run(
            52901493995,
            "failure",
            "2026-12-30T12:00:00Z",
            workflow="Dependabot Updates",
        )
        runs = [
            run(900, "success", "2027-01-01T10:00:00Z", workflow="Dependabot Updates")
        ]
        self.assertEqual(
            self.verdict(title, runs, cited=cited)["verdict"], "stale-green"
        )

    def test_cited_run_from_a_different_workflow_is_never_closed(self):
        # A Dependabot update title names a job ("npm_and_yarn in ..."),
        # not a repository workflow; its run belongs to another workflow.
        title = (
            "main CI failure: npm_and_yarn in /pkgs/id for ws - "
            "Update #1840454386 (run 52901493995)"
        )
        cited = run(52901493995, "failure", "2026-12-30T12:00:00Z", workflow="other")
        runs = [
            run(900, "success", "2027-01-01T10:00:00Z", workflow="Dependabot Updates")
        ]
        self.assertEqual(
            self.verdict(title, runs, cited=cited)["verdict"], "unverified-name"
        )

    def test_other_branch_green_does_not_count(self):
        title = "main CI failure: id (run 100)"
        runs = [
            run(200, "success", "2027-01-01T08:00:00Z", branch="feature"),
            run(100, "failure", "2026-12-30T12:00:00Z"),
        ]
        self.assertEqual(self.verdict(title, runs)["verdict"], "no-newer-run")

    def test_unfinished_run_is_not_evidence(self):
        title = "main CI failure: id (run 100)"
        runs = [
            run(200, "success", "2027-01-01T08:00:00Z", status="in_progress"),
            run(100, "failure", "2026-12-30T12:00:00Z"),
        ]
        self.assertEqual(self.verdict(title, runs)["verdict"], "no-newer-run")

    def test_unparseable_title_is_skipped(self):
        result = self.verdict("main CI failure without a run id", [])
        self.assertEqual(result["verdict"], "unparsed-title")


class ReconcileTests(unittest.TestCase):
    RUNS: ClassVar[dict] = {
        "id": [
            run(200, "success", "2027-01-01T08:00:00Z"),
            run(100, "failure", "2026-12-30T12:00:00Z"),
        ]
    }

    def cited(self, run_id):
        return next((r for r in self.RUNS["id"] if r["databaseId"] == run_id), None)

    def test_protected_labels_are_never_closed(self):
        stale_title = "main CI failure: id (run 100)"
        held = issue(2, stale_title, labels=["main-broken"])
        results = m.reconcile(
            "developing-today/code",
            [held],
            lambda w: self.RUNS[w],
            "main",
            1,
            self.cited,
        )
        self.assertEqual(results[0]["verdict"], "protected-label")

        plain = issue(3, stale_title)
        results = m.reconcile(
            "developing-today/code",
            [plain],
            lambda w: self.RUNS[w],
            "main",
            1,
            self.cited,
        )
        self.assertEqual(results[0]["verdict"], "stale-green")

    def test_probe_error_is_recorded_not_raised(self):
        def boom(_workflow):
            raise subprocess.CalledProcessError(1, ["gh", "run", "list"])

        results = m.reconcile(
            "developing-today/code",
            [issue(4, "main CI failure: id (run 100)")],
            boom,
            "main",
            1,
            self.cited,
        )
        self.assertEqual(results[0]["verdict"], "probe-error")

    def test_counts_and_render_observe_only(self):
        results = m.reconcile(
            "developing-today/code",
            [issue(5, "main CI failure: id (run 100)")],
            lambda w: self.RUNS[w],
            "main",
            1,
            self.cited,
        )
        self.assertEqual(m.counts(results), {"stale-green": 1})
        text = m.render(results, [], apply=False)
        self.assertIn("1 tracker(s) would be closed with --apply", text)


class ResolverTests(unittest.TestCase):
    """The workflow-name resolver keeps `gh run list --workflow` unambiguous."""

    def resolve(self, workflows, name):
        from unittest import mock

        with mock.patch.object(m, "gh_json", lambda _args: workflows):
            return m.load_workflow_id("developing-today/code", name)

    def test_single_active_match_resolves(self):
        workflows = [
            {
                "id": 7,
                "name": "id",
                "path": ".github/workflows/id.yml",
                "state": "active",
            }
        ]
        self.assertEqual(self.resolve(workflows, "id"), 7)

    def test_retired_name_sharing_is_resolved_to_the_active_one(self):
        workflows = [
            {
                "id": 1,
                "name": "Daily Codebase Innovation & Maintenance",
                "path": ".github/workflows/daily-codebase-ideation.yml",
                "state": "active",
            },
            {
                "id": 2,
                "name": "Daily Codebase Innovation & Maintenance",
                "path": ".github/workflows/jules-daily-codebase-ideation.yml",
                "state": "deleted",
            },
        ]
        self.assertEqual(
            self.resolve(workflows, "Daily Codebase Innovation & Maintenance"), 1
        )

    def test_dependabot_job_title_resolves_to_dependabot_workflow(self):
        workflows = [
            {
                "id": 12,
                "name": "Dependabot Updates",
                "path": ".github/workflows/dependabot.yml",
                "state": "active",
            }
        ]
        self.assertEqual(
            self.resolve(workflows, "npm_and_yarn in /pkgs/id for ws - Update #1"), 12
        )

    def test_dependabot_tar_job_title_resolves_to_dependabot_workflow(self):
        workflows = [
            {
                "id": 12,
                "name": "Dependabot Updates",
                "path": "dynamic/dependabot/dependabot-updates",
                "state": "active",
            }
        ]
        self.assertEqual(
            self.resolve(
                workflows,
                "npm_and_yarn in /pkgs/grok-cli for tar - Update #1840454388",
            ),
            12,
        )

    def test_missing_workflow_is_unverified(self):
        with self.assertRaises(m.UnverifiedWorkflow):
            self.resolve([], "npm_and_yarn in /pkgs/id for ws - Update #1")

    def test_only_retired_workflow_is_unverified(self):
        workflows = [
            {
                "id": 2,
                "name": "agents",
                "path": ".github/workflows/agents.yml",
                "state": "disabled",
            }
        ]
        with self.assertRaises(m.UnverifiedWorkflow):
            self.resolve(workflows, "agents")

    def test_two_active_workflows_are_ambiguous(self):
        workflows = [
            {"id": 1, "name": "dup", "path": "a.yml", "state": "active"},
            {"id": 2, "name": "dup", "path": "b.yml", "state": "active"},
        ]
        with self.assertRaises(m.UnverifiedWorkflow):
            self.resolve(workflows, "dup")


class FixtureCLITests(unittest.TestCase):
    """End-to-end over the fixture path: no GitHub read, no write."""

    def run_cli(self, fixture, *extra):
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as fh:
            json.dump(fixture, fh)
            path = fh.name
        try:
            return subprocess.run(
                [sys.executable, "-I", SCRIPT, "--fixture", path, *extra],
                capture_output=True,
                text=True,
                check=False,
                timeout=60,
            )
        finally:
            os.unlink(path)

    def test_fixture_apply_still_writes_nothing(self):
        fixture = {
            "issues": [
                issue(1, "main CI failure: id (run 100)"),
                issue(2, "main CI failure: other (run 101)"),
            ],
            "runs": {
                "id": [
                    run(200, "success", "2027-01-01T08:00:00Z", workflow="id"),
                    run(100, "failure", "2026-12-30T12:00:00Z", workflow="id"),
                ],
                "other": [
                    run(101, "failure", "2026-12-30T12:00:00Z", workflow="other"),
                    run(201, "failure", "2027-01-01T08:00:00Z", workflow="other"),
                ],
            },
        }
        proc = self.run_cli(fixture, "--apply")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn("fixture mode is observe-only", proc.stderr)
        self.assertIn("1\tstale-green\tid", proc.stdout)
        self.assertIn("2\tstill-red\tother", proc.stdout)

    def test_dependabot_title_uses_workflow_history_in_fixture(self):
        fixture = {
            "issues": [
                issue(
                    1,
                    "main CI failure: npm_and_yarn in /pkgs/id for ws - "
                    "Update #1840454386 (run 55)",
                )
            ],
            "runs": {
                "Dependabot Updates": [
                    run(
                        77,
                        "success",
                        "2027-01-01T08:00:00Z",
                        workflow="Dependabot Updates",
                    )
                ]
            },
            "cited": {
                "55": run(
                    55,
                    "failure",
                    "2026-12-30T12:00:00Z",
                    workflow="Dependabot Updates",
                )
            },
        }
        proc = self.run_cli(fixture)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn(
            "1\tstale-green\tnpm_and_yarn in /pkgs/id for ws - Update #1840454386",
            proc.stdout,
        )

    def test_report_json_shape(self):
        fixture = {
            "issues": [issue(1, "main CI failure: id (run 100)")],
            "runs": {
                "id": [
                    run(200, "success", "2027-01-01T08:00:00Z"),
                    run(100, "failure", "2026-12-30T12:00:00Z"),
                ]
            },
        }
        with tempfile.TemporaryDirectory() as tmp:
            report = os.path.join(tmp, "report.json")
            proc = self.run_cli(fixture, "--report", report)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            with open(report, encoding="utf-8") as handle:
                data = json.load(handle)
            self.assertEqual(data["counts"], {"stale-green": 1})
            self.assertEqual(data["results"][0]["verdict"], "stale-green")
            self.assertEqual(data["results"][0]["workflow"], "id")

    def test_unknown_flag_is_a_usage_error(self):
        proc = subprocess.run(
            [sys.executable, "-I", SCRIPT, "--nonsense"],
            capture_output=True,
            text=True,
            check=False,
            timeout=60,
        )
        self.assertEqual(proc.returncode, 2)
        self.assertIn("unrecognized arguments", proc.stderr)

    def test_bad_now_is_rejected_before_reads(self):
        proc = subprocess.run(
            [sys.executable, "-I", SCRIPT, "--now", "today"],
            capture_output=True,
            text=True,
            check=False,
            timeout=60,
        )
        self.assertNotEqual(proc.returncode, 0)


if __name__ == "__main__":
    unittest.main()
