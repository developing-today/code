"""Unit tests for P0.2-P0.7 blocker hygiene and forensic audit planners.

Test oracle: golden sample_graph.json fixture & P0-P3 playbook invariants.
"""

from __future__ import annotations

import os
import subprocess
import tempfile
import sys
import unittest
import unittest.mock
from datetime import UTC, datetime
from pathlib import Path

_ROOT = Path(__file__).resolve().parent.parent
if str(_ROOT) not in sys.path:
    sys.path.insert(0, str(_ROOT))

from graph_hygiene.manifests import load_p0_p3_manifests
from graph_hygiene.models import GraphSnapshot
from graph_hygiene.p0_audit import (
    plan_p0_3,
    plan_p0_4,
    plan_p0_7,
    verify_commit_on_main,
)
from graph_hygiene.p0_blockers import plan_p0_2, plan_p0_5, plan_p0_6, plan_p0_blockers

FIXTURE_PATH = Path(__file__).resolve().parent / "fixtures" / "sample_graph.json"


class TestP0Modules(unittest.TestCase):
    def setUp(self) -> None:
        self.snapshot = GraphSnapshot.load_fixture(FIXTURE_PATH)
        self.manifest = load_p0_p3_manifests()
        self.now = datetime(2026, 11, 30, 8, 0, 0, tzinfo=UTC)

    def test_p0_2_handles_14866_slices_and_respects_user_review(self) -> None:
        actions = plan_p0_2(self.snapshot, self.manifest, now_utc=self.now)
        by_issue = {a.issue_number: a for a in actions if a.mutates}

        self.assertIn(14943, by_issue)
        self.assertFalse(by_issue[14943].safety.allowed)  # type: ignore[union-attr]

        self.assertIn(14946, by_issue)
        self.assertTrue(by_issue[14946].safety.allowed)  # type: ignore[union-attr]
        self.assertEqual(
            by_issue[14946].params["remove_labels"], ["status/in-progress"]
        )
        self.assertEqual(by_issue[14946].params["add_labels"], ["status/blocked"])

        self.assertIn(14952, by_issue)
        self.assertTrue(by_issue[14952].safety.allowed)  # type: ignore[union-attr]
        self.assertEqual(by_issue[14952].params["add_labels"], ["status/blocked"])

    def test_p0_5_holds_14403_and_never_mutates_queue_blocked(self) -> None:
        actions = plan_p0_5(self.snapshot, self.manifest, now_utc=self.now)

        # #14403 must be held as audit_only while #9155/#13685 are open!
        a14403 = [a for a in actions if a.issue_number == 14403]
        self.assertEqual(len(a14403), 1)
        self.assertFalse(a14403[0].mutates)
        self.assertEqual(a14403[0].action_type, "audit_only")

        # #6276 & #10155 & #1241 remove status/* only; #10155 & #1241 emit monitor_reconcile_needed for queue/blocked
        for a in actions:
            for lbl in (
                *(a.params.get("add_labels") or ()),
                *(a.params.get("remove_labels") or ()),
            ):
                self.assertFalse(
                    lbl.startswith("queue/"), f"Unexpected queue/* mutation: {lbl}"
                )

        reconcile_issues = {
            a.issue_number
            for a in actions
            if a.action_type == "monitor_reconcile_needed"
        }
        self.assertIn(10155, reconcile_issues)
        self.assertIn(1241, reconcile_issues)

        # #4825 updated 5m before self.now -> blocked by 15m cooldown
        a4825 = [a for a in actions if a.issue_number == 4825 and a.mutates]
        self.assertEqual(len(a4825), 1)
        self.assertFalse(a4825[0].safety.allowed)  # type: ignore[union-attr]

    def test_p0_6_special_cases_umbrella_1400_and_dedups_p0_2(self) -> None:
        actions = plan_p0_blockers(self.snapshot, self.manifest, now_utc=self.now)
        a1400 = [a for a in actions if a.issue_number == 1400]
        self.assertEqual(len(a1400), 1)
        self.assertFalse(a1400[0].mutates)
        self.assertTrue(a1400[0].params.get("umbrella_exception"))

        # #14946 should only be planned once (in P0.2, not duplicated in P0.6)
        a14946 = [a for a in actions if a.issue_number == 14946 and a.mutates]
        self.assertEqual(len(a14946), 1)

        # #5203 eligible in P0.6; #9448 blocked by user/review
        p06 = plan_p0_6(self.snapshot, self.manifest, now_utc=self.now)
        p06_map = {a.issue_number: a for a in p06 if a.mutates}
        self.assertTrue(p06_map[5203].safety.allowed)  # type: ignore[union-attr]
        self.assertFalse(p06_map[9448].safety.allowed)  # type: ignore[union-attr]

    def test_p0_3_proof_cannot_authorize_closure(self) -> None:
        # Default (allow_close=False) -> strictly audit_only
        default_acts = plan_p0_3(self.snapshot, self.manifest, now_utc=self.now)
        self.assertEqual(len(default_acts), 3)
        self.assertTrue(all(not a.mutates for a in default_acts))

        # allow_close=True WITHOUT repo_dir -> still audit_only
        no_git_acts = plan_p0_3(
            self.snapshot, self.manifest, now_utc=self.now, allow_close=True
        )
        self.assertTrue(all(not a.mutates for a in no_git_acts))

        # allow_close=True WITH mock git proof returning 0 -> still audit only
        def fake_git_ok(
            cmd: list[str], **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            return subprocess.CompletedProcess(cmd, 0, "", "")

        verified_acts = plan_p0_3(
            self.snapshot,
            self.manifest,
            now_utc=self.now,
            repo_dir="/tmp/fake-repo",
            allow_close=True,
            git_runner=fake_git_ok,
        )
        self.assertTrue(
            all(a.action_type == "audit_only" and not a.mutates for a in verified_acts)
        )
        a9434 = next(a for a in verified_acts if a.issue_number == 9434)
        self.assertEqual(a9434.params["direct_unlocks"], [9448])

    def test_p0_4_computes_transitive_unlocks_and_never_autocloses_8581(self) -> None:
        audit_acts = plan_p0_4(self.snapshot, self.manifest, now_utc=self.now)
        a8581 = next(a for a in audit_acts if a.issue_number == 8581)
        self.assertFalse(a8581.mutates)
        self.assertEqual(a8581.params["direct_unlocks"], [8583])
        self.assertEqual(a8581.params["transitive_unlocks"], [8583, 8585])

        # With post_decision_comment=True -> plans add_comment (never close_issue)
        comment_acts = plan_p0_4(
            self.snapshot, self.manifest, now_utc=self.now, post_decision_comment=True
        )
        c8581 = next(a for a in comment_acts if a.issue_number == 8581)
        self.assertEqual(c8581.action_type, "add_comment")
        self.assertTrue(c8581.mutates)

        # #9084 dependent #10155 reported as silently unblocked
        dep10155 = next(a for a in audit_acts if a.issue_number == 10155)
        self.assertTrue(dep10155.params["has_stale_closed_root_edge"])
        self.assertTrue(dep10155.params["silently_unblocked"])

    def test_p0_7_audits_all_xaltha_rulesets_pr_and_16050(self) -> None:
        acts = plan_p0_7(self.snapshot, self.manifest)
        # 22 Xaltha + 10 personal rulesets + 1 draft PR #16943 + 1 external secret #16050 = 34
        self.assertEqual(len(acts), 34)
        self.assertTrue(all(not a.mutates for a in acts))
        a16050 = next(a for a in acts if a.issue_number == 16050)
        self.assertEqual(a16050.params["category"], "class_c_external_secret_sync")

    def test_p0_4_post_decision_comment_is_idempotent_when_marker_present(self) -> None:
        from graph_hygiene.models import CommentRef
        from graph_hygiene.p0_audit import P0_4_DECISION_MARKER

        self.snapshot.issues[8581].comments.append(
            CommentRef(
                id="C_EXISTING",
                author="bot",
                created_at="2026-11-30T07:00:00Z",
                body=f"### {P0_4_DECISION_MARKER}\n\nAlready posted.",
            )
        )
        acts = plan_p0_4(
            self.snapshot, self.manifest, now_utc=self.now, post_decision_comment=True
        )
        a8581 = next(a for a in acts if a.issue_number == 8581)
        self.assertFalse(a8581.mutates)
        self.assertEqual(a8581.action_type, "audit_only")
        self.assertTrue(a8581.params.get("already_posted"))

    def test_p0_5_protects_class_c_d5_a_gates_from_losing_status_blocked(self) -> None:
        from graph_hygiene.models import IssueRef

        # #1097 is a Class [C] D5-a hardware gate; even with a closed native blocker and
        # no 5-label hard safety stop, P0.5 MUST hold and never strip status/blocked.
        gate = self.snapshot.issues[1097]
        gate.labels = ["status/blocked"]
        gate.blocked_by = [IssueRef(id="I_9990", number=9990, state="CLOSED")]

        acts = plan_p0_5(self.snapshot, self.manifest, now_utc=self.now)
        a1097 = [a for a in acts if a.issue_number == 1097]
        self.assertEqual(len(a1097), 1)
        self.assertFalse(a1097[0].mutates)
        self.assertEqual(a1097[0].action_type, "audit_only")
        self.assertTrue(a1097[0].params.get("class_c_protected"))


class TestVerifyCommitOnMainGitEnv(unittest.TestCase):
    """#24249: leaked GIT_* env must not prove ancestry in a decoy repo."""

    def test_runner_gets_scrubbed_env_and_timeout(self) -> None:
        calls = []

        def runner(argv, **kwargs):
            calls.append(kwargs)
            return subprocess.CompletedProcess(argv, 0, stdout="", stderr="")

        leaked = {
            name: "/decoy"
            for name in (
                "GIT_DIR",
                "GIT_WORK_TREE",
                "GIT_INDEX_FILE",
                "GIT_OBJECT_DIRECTORY",
                "GIT_ALTERNATE_OBJECT_DIRECTORIES",
                "GIT_COMMON_DIR",
            )
        }
        with unittest.mock.patch.dict(os.environ, {**leaked, "DD_KEEP": "1"}):
            ok, _ = verify_commit_on_main("/repo", "a" * 40, runner=runner)
        self.assertTrue(ok)
        self.assertEqual(len(calls), 2)
        for kwargs in calls:
            self.assertEqual(kwargs["timeout"], 10)
            for name in leaked:
                self.assertNotIn(name, kwargs["env"])
            self.assertEqual(kwargs["env"].get("DD_KEEP"), "1")

    def test_timeout_and_oserror_fail_closed(self) -> None:
        def timing_out(argv, **kwargs):
            raise subprocess.TimeoutExpired(argv, kwargs.get("timeout"))

        def missing(argv, **kwargs):
            raise OSError("no git")

        for runner in (timing_out, missing):
            ok, detail = verify_commit_on_main("/repo", "b" * 40, runner=runner)
            self.assertFalse(ok)
            self.assertIn("failed closed", detail)

    def test_decoy_repo_commit_does_not_verify_against_real_repo(self) -> None:
        def git(repo, *args):
            env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
            subprocess.run(
                ["git", "-C", str(repo), *args],
                check=True,
                capture_output=True,
                text=True,
                env=env,
            )

        with tempfile.TemporaryDirectory() as td:
            real, decoy = Path(td) / "real", Path(td) / "decoy"
            for repo in (real, decoy):
                repo.mkdir()
                git(repo, "init", "-q", "-b", "main")
                git(repo, "config", "user.email", "dd@example.invalid")
                git(repo, "config", "user.name", "Lane DD")
                (repo / "f.txt").write_text(repo.name)
                git(repo, "add", "f.txt")
                git(repo, "commit", "-qm", repo.name)
            env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
            decoy_sha = subprocess.run(
                ["git", "-C", str(decoy), "rev-parse", "HEAD"],
                check=True,
                capture_output=True,
                text=True,
                env=env,
            ).stdout.strip()
            # Sanity: the decoy commit verifies against the decoy itself.
            ok, _ = verify_commit_on_main(decoy, decoy_sha)
            self.assertTrue(ok)
            # Under a leaked GIT_DIR pointing at the decoy, the real-repo
            # proof must still judge the real repo and refuse.
            with unittest.mock.patch.dict(os.environ, {"GIT_DIR": str(decoy / ".git")}):
                ok, _ = verify_commit_on_main(real, decoy_sha)
            self.assertFalse(ok)


if __name__ == "__main__":
    unittest.main()
