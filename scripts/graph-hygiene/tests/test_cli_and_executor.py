"""Unit tests for #3352 CLI contract, GraphQL client pagination/errors, and executor engine.

Test oracle: doc/agents/operator-script-argument-contract.md (#3352), GitHub GraphQL
error payload formats, and executor batch-cap / permission-block invariants.
All temporary files are written strictly inside `tempfile.TemporaryDirectory()`.
"""

from __future__ import annotations

import io
import json
import subprocess
import sys
import tempfile
import unittest
from datetime import UTC, datetime
from pathlib import Path
from unittest.mock import patch

_ROOT = Path(__file__).resolve().parent.parent
if str(_ROOT) not in sys.path:
    sys.path.insert(0, str(_ROOT))

import hygiene
from graph_hygiene.executor import run_plan
from graph_hygiene.graphql_client import (
    AuthError,
    GitHubGraphQLClient,
    NotFoundError,
    PermissionBlockedError,
    RateLimitError,
    classify_gh_error,
)
from graph_hygiene.models import GraphSnapshot, IssueRef, PlannedAction, SafetyDecision

FIXTURE_PATH = Path(__file__).resolve().parent / "fixtures" / "sample_graph.json"


class TestGraphQLClientAndErrors(unittest.TestCase):
    def test_error_classification_covers_all_types(self) -> None:
        # HTTP 403 / FORBIDDEN / Resource not accessible by integration
        out_403 = json.dumps(
            {
                "data": {"removeBlockedBy": None},
                "errors": [
                    {
                        "type": "FORBIDDEN",
                        "message": "Resource not accessible by integration",
                    }
                ],
            }
        )
        _, err = classify_gh_error(
            1, out_403, "gh: Resource not accessible by integration (HTTP 403)"
        )
        self.assertIsInstance(err, PermissionBlockedError)

        # Rate limit (even when HTTP 403 secondary rate limit)
        out_rl = json.dumps(
            {"errors": [{"type": "RATE_LIMITED", "message": "API rate limit exceeded"}]}
        )
        _, err_rl = classify_gh_error(
            1, out_rl, "gh: API rate limit exceeded (HTTP 403)"
        )
        self.assertIsInstance(err_rl, RateLimitError)

        # Auth error
        _, err_auth = classify_gh_error(
            1, '{"message":"Bad credentials","status":"401"}', "HTTP 401"
        )
        self.assertIsInstance(err_auth, AuthError)

        # Not found
        out_nf = json.dumps(
            {
                "data": {"repository": {"issue": None}},
                "errors": [
                    {"type": "NOT_FOUND", "message": "Could not resolve to an Issue"}
                ],
            }
        )
        _, err_nf = classify_gh_error(1, out_nf, "gh: Could not resolve to an Issue")
        self.assertIsInstance(err_nf, NotFoundError)

    def test_manual_cursor_pagination_inner_overflow_and_null_guards(self) -> None:
        calls: list[dict[str, object]] = []

        def fake_runner(
            cmd: list[str], *, input: str, **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            req = json.loads(input)
            calls.append(req)
            query = req["query"]
            variables = req["variables"]

            if "issues(states: [OPEN]" in query:
                if variables.get("endCursor") is None:
                    payload = {
                        "data": {
                            "repository": {
                                "issues": {
                                    "pageInfo": {
                                        "hasNextPage": True,
                                        "endCursor": "CUR_P1",
                                    },
                                    "nodes": [
                                        None,
                                        {
                                            "id": "I_1",
                                            "number": 1,
                                            "title": "Nullable & overflow issue",
                                            "state": "OPEN",
                                            "updatedAt": "2026-11-29T12:00:00Z",
                                            "url": "https://example/1",
                                            "body": "",
                                            "assignees": {"nodes": [None]},
                                            "labels": None,
                                            "blockedBy": {
                                                "pageInfo": {
                                                    "hasNextPage": True,
                                                    "endCursor": "BB_C1",
                                                },
                                                "nodes": [
                                                    {
                                                        "id": "I_2",
                                                        "number": 2,
                                                        "state": "OPEN",
                                                    }
                                                ],
                                            },
                                            "blocking": {
                                                "pageInfo": {"hasNextPage": False},
                                                "nodes": [],
                                            },
                                            "parent": None,
                                            "subIssues": {
                                                "pageInfo": {"hasNextPage": False},
                                                "nodes": [],
                                            },
                                            "subIssuesSummary": {
                                                "total": 0,
                                                "completed": 0,
                                                "percentCompleted": 0,
                                            },
                                            "issueDependenciesSummary": {
                                                "blockedBy": 2,
                                                "blocking": 0,
                                                "totalBlockedBy": 2,
                                                "totalBlocking": 0,
                                            },
                                        },
                                    ],
                                }
                            }
                        }
                    }
                else:
                    payload = {
                        "data": {
                            "repository": {
                                "issues": {
                                    "pageInfo": {
                                        "hasNextPage": False,
                                        "endCursor": None,
                                    },
                                    "nodes": [
                                        {
                                            "id": "I_2",
                                            "number": 2,
                                            "title": "Page 2 issue",
                                            "state": "OPEN",
                                            "updatedAt": "2026-11-29T12:00:00Z",
                                            "labels": {
                                                "pageInfo": {"hasNextPage": False},
                                                "nodes": [
                                                    {
                                                        "id": "LA_1",
                                                        "name": "status/triaged",
                                                    }
                                                ],
                                            },
                                            "blockedBy": {
                                                "pageInfo": {"hasNextPage": False},
                                                "nodes": [],
                                            },
                                            "blocking": {
                                                "pageInfo": {"hasNextPage": False},
                                                "nodes": [],
                                            },
                                            "parent": None,
                                            "subIssues": {
                                                "pageInfo": {"hasNextPage": False},
                                                "nodes": [],
                                            },
                                        }
                                    ],
                                }
                            }
                        }
                    }
                return subprocess.CompletedProcess(cmd, 0, json.dumps(payload), "")

            if "issue(number: $number)" in query and "blockedBy(" in query:
                payload = {
                    "data": {
                        "repository": {
                            "issue": {
                                "blockedBy": {
                                    "pageInfo": {
                                        "hasNextPage": False,
                                        "endCursor": None,
                                    },
                                    "nodes": [
                                        {"id": "I_3", "number": 3, "state": "CLOSED"}
                                    ],
                                }
                            }
                        }
                    }
                }
                return subprocess.CompletedProcess(cmd, 0, json.dumps(payload), "")

            if "labels(first: 100, after: $endCursor)" in query:
                payload = {
                    "data": {
                        "repository": {
                            "labels": {
                                "pageInfo": {"hasNextPage": False, "endCursor": None},
                                "nodes": [{"id": "LA_1", "name": "status/triaged"}],
                            }
                        }
                    }
                }
                return subprocess.CompletedProcess(cmd, 0, json.dumps(payload), "")

            if "comments(last:" in query:
                payload = {
                    "data": {
                        "repository": {
                            "i1": {
                                "comments": {
                                    "nodes": [
                                        {
                                            "id": "C_1",
                                            "createdAt": "2026-11-29T12:00:00Z",
                                            "body": "Ghost comment",
                                            "author": None,
                                        }
                                    ]
                                }
                            }
                        }
                    }
                }
                return subprocess.CompletedProcess(cmd, 0, json.dumps(payload), "")

            if ": issue(number:" in query and "labels(first: 100)" in query:
                # Ref-label enrichment fetch: ref-only endpoints carry no labels here.
                import re as _re

                aliases = _re.findall(r"i(\d+): issue\(number:", query)
                payload = {
                    "data": {
                        "repository": {
                            f"i{n}": {"labels": {"nodes": []}} for n in aliases
                        }
                    }
                }
                return subprocess.CompletedProcess(cmd, 0, json.dumps(payload), "")

            raise AssertionError(f"Unexpected query: {query}")

        client = GitHubGraphQLClient(repo="developing-today/code", runner=fake_runner)
        snap = client.fetch_open_issues()
        self.assertEqual(sorted(snap.issues), [1, 2])
        # Issue #1 pulled BOTH page 1 blocker (#2) AND overflow page 2 blocker (#3)
        self.assertEqual([b.number for b in snap.issues[1].blocked_by], [2, 3])
        self.assertEqual(snap.issues[1].labels, [])
        self.assertIsNone(snap.issues[1].parent)
        self.assertIn("status/triaged", snap.labels_by_name)

        # Comments fetcher handles author: None cleanly
        comments = client.fetch_comments_for_issues([1])
        self.assertEqual(len(comments[1]), 1)
        self.assertIsNone(comments[1][0].author)

        # Empty labelIds rejected before invoking gh
        with self.assertRaises(ValueError):
            client.add_labels("I_1", [])
        with self.assertRaises(ValueError):
            client.remove_labels("I_1", [])


class TestCLIAndExecutor(unittest.TestCase):
    def test_3352_argument_contract_exits_2_before_io(self) -> None:
        bad_argvs = [
            ["--unknown-flag", "verify-dag"],
            ["verify-dag", "--bogus"],
            ["verify-dag", "stray-positional"],
            ["p1-edges", "--batch-size", "0"],
            ["p1-edges", "--batch-size", "26"],
            ["p1-edges", "--cooldown-minutes", "-1"],
            ["p1-edges", "--dry-run", "--apply"],
            ["verify-dag", "--apply"],
            ["class-c", "--apply"],
            ["verify-dag", "--repo", "not-a-repo"],
            ["verify-dag", "--now-utc", "not-a-timestamp"],
        ]
        for argv in bad_argvs:
            stderr_buf = io.StringIO()
            with patch("sys.stderr", stderr_buf), self.assertRaises(SystemExit) as ctx:
                hygiene.main(argv)
            self.assertEqual(ctx.exception.code, 2, f"Expected exit 2 for argv={argv}")

    def test_cli_offline_subcommands_and_audit_log_in_tempdir(self) -> None:
        with tempfile.TemporaryDirectory() as tmpdir:
            for subcmd, extra in [
                ("verify-dag", []),
                ("p0-blockers", ["--dry-run"]),
                ("p0-audit", ["--dry-run"]),
                ("p1-edges", ["--dry-run"]),
                ("p3-hierarchy", ["--dry-run"]),
                ("class-c", []),
            ]:
                audit_file = Path(tmpdir) / f"{subcmd}.json"
                stdout_buf = io.StringIO()
                with patch("sys.stdout", stdout_buf):
                    rc = hygiene.main(
                        [
                            subcmd,
                            "--fixture",
                            str(FIXTURE_PATH),
                            "--now-utc",
                            "2026-11-30T08:00:00Z",
                            "--audit-log",
                            str(audit_file),
                            "--json",
                            *extra,
                        ]
                    )
                self.assertEqual(rc, 0, f"Subcommand {subcmd} failed with rc={rc}")
                self.assertTrue(audit_file.exists())
                data = json.loads(audit_file.read_text(encoding="utf-8"))
                self.assertEqual(data["command"], subcmd)
                self.assertEqual(data["pre_tarjan_cycles"], [])
                self.assertEqual(data["post_tarjan_cycles"], [])

    def test_executor_enforces_batch_cap_and_handles_http_403_gracefully(self) -> None:
        snap = GraphSnapshot.load_fixture(FIXTURE_PATH)
        now = datetime(2026, 11, 30, 8, 0, 0, tzinfo=UTC)

        # Create 5 eligible remove_blocked_by actions, cap at batch_size=2
        actions = [
            PlannedAction(
                playbook_id="P1.2",
                action_type="remove_blocked_by",
                issue_number=6284,
                issue_id="I_6284",
                summary=f"Synthetic prune #{idx}",
                params={
                    "blocked_issue": 6284,
                    "blocking_issue": 10695 + idx,
                    "blocked_issue_id": "I_6284",
                    "blocking_issue_id": f"I_CLOSED_{idx}",
                },
                mutates=True,
                safety=SafetyDecision(allowed=True, reason="ok"),
                phase=15,
            )
            for idx in range(5)
        ]

        # 1. Dry-run with batch_size=2 -> 2 dry_run, 3 skipped_batch_cap
        with tempfile.TemporaryDirectory() as tmpdir:
            log_path = Path(tmpdir) / "batch.json"
            rec = run_plan(
                command="p1-edges",
                snapshot=snap,
                actions=actions,
                apply=False,
                batch_size=2,
                audit_log_path=log_path,
                now_utc=now,
            )
            self.assertEqual(rec.counts.get("dry_run"), 2)
            self.assertEqual(rec.counts.get("skipped_batch_cap"), 3)
            self.assertTrue(log_path.exists())

        # 2. Apply with mocked HTTP 403 PermissionBlockedError -> clean structured record, no crash!
        def runner_403(
            cmd: list[str], **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            body = json.dumps(
                {
                    "message": "Resource not accessible by integration",
                    "status": "403",
                }
            )
            return subprocess.CompletedProcess(
                cmd, 1, body, "gh: Resource not accessible by integration (HTTP 403)\n"
            )

        client_403 = GitHubGraphQLClient(
            repo="developing-today/code", runner=runner_403
        )
        rec_403 = run_plan(
            command="p1-edges",
            snapshot=snap,
            actions=actions[:2],
            apply=True,
            client=client_403,
            batch_size=2,
            now_utc=now,
        )
        self.assertTrue(rec_403.permission_blocked)
        self.assertIsNotNone(rec_403.permission_error)
        self.assertEqual(rec_403.counts.get("permission_blocked"), 2)

        # CLI returns exit code 4 on PermissionBlockedError
        stdout_buf = io.StringIO()
        with patch("sys.stdout", stdout_buf):
            rc = hygiene.main(
                [
                    "p1-edges",
                    "--prune-closed",
                    "--only-issue",
                    "6284",
                    "--batch-size",
                    "1",
                    "--apply",
                    "--fixture",
                    str(FIXTURE_PATH),
                    "--now-utc",
                    "2026-11-30T08:00:00Z",
                ],
                client=client_403,
            )
        self.assertEqual(rc, 4)

    def test_executor_apply_dispatches_all_mutation_types(self) -> None:
        snap = GraphSnapshot.load_fixture(FIXTURE_PATH)
        now = datetime(2026, 11, 30, 8, 0, 0, tzinfo=UTC)
        recorded_mutations: list[tuple[str, dict[str, object]]] = []

        def fake_ok_runner(
            cmd: list[str], *, input: str, **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            req = json.loads(input)
            recorded_mutations.append((req["query"], req["variables"]))
            return subprocess.CompletedProcess(
                cmd, 0, json.dumps({"data": {"ok": True}}), ""
            )

        client = GitHubGraphQLClient(
            repo="developing-today/code", runner=fake_ok_runner
        )
        ok_safety = SafetyDecision(allowed=True, reason="ok")
        actions = [
            PlannedAction(
                playbook_id="P1.2",
                action_type="remove_blocked_by",
                issue_number=6284,
                issue_id="I_6284",
                summary="remove closed blocker",
                params={
                    "blocked_issue": 6284,
                    "blocking_issue": 10695,
                    "blocked_issue_id": "I_6284",
                    "blocking_issue_id": "I_10695",
                },
                mutates=True,
                safety=ok_safety,
                phase=15,
            ),
            PlannedAction(
                playbook_id="P1.3",
                action_type="add_blocked_by",
                issue_number=13107,
                issue_id="I_13107",
                summary="add book gate",
                params={
                    "blocked_issue": 13107,
                    "blocking_issue": 13105,
                    "blocked_issue_id": "I_13107",
                    "blocking_issue_id": "I_13105",
                },
                mutates=True,
                safety=ok_safety,
                phase=25,
            ),
            PlannedAction(
                playbook_id="P0.6",
                action_type="replace_labels",
                issue_number=5203,
                issue_id="I_5203",
                summary="replace labels",
                params={
                    "add_labels": ["status/blocked"],
                    "remove_labels": ["status/in-progress"],
                },
                mutates=True,
                safety=ok_safety,
                phase=30,
            ),
            PlannedAction(
                playbook_id="P3.1",
                action_type="remove_sub_issue",
                issue_number=1184,
                issue_id="I_1184",
                summary="detach closed sub-issue",
                params={"parent_issue_id": "I_1184", "sub_issue_id": "I_2001"},
                mutates=True,
                safety=ok_safety,
                phase=40,
            ),
            PlannedAction(
                playbook_id="P3.1",
                action_type="add_sub_issue",
                issue_number=10390,
                issue_id="I_10390",
                summary="reparent design mill",
                params={
                    "parent_issue_id": "I_10389",
                    "sub_issue_id": "I_10390",
                    "replace_parent": True,
                },
                mutates=True,
                safety=ok_safety,
                phase=40,
            ),
            PlannedAction(
                playbook_id="P0.4",
                action_type="add_comment",
                issue_number=8581,
                issue_id="I_8581",
                summary="decision comment",
                params={"body": "Decision options"},
                mutates=True,
                safety=ok_safety,
                phase=50,
            ),
            PlannedAction(
                playbook_id="P0.3",
                action_type="close_issue",
                issue_number=9443,
                issue_id="I_9443",
                summary="close verified landed root",
                params={"state_reason": "COMPLETED"},
                mutates=True,
                safety=ok_safety,
                phase=50,
            ),
        ]

        # Oracle: even a pre-approved legacy close rejects the entire batch before I/O.
        from graph_hygiene.safety import SafetyStopError

        with self.assertRaises(SafetyStopError):
            run_plan(
                command="legacy",
                snapshot=snap,
                actions=actions,
                apply=True,
                client=client,
                now_utc=now,
            )
        self.assertEqual(recorded_mutations, [])
        actions.pop()
        rec = run_plan(
            command="full-dispatch-test",
            snapshot=snap,
            actions=actions,
            apply=True,
            client=client,
            batch_size=25,
            now_utc=now,
        )
        self.assertEqual(rec.counts.get("applied"), 6)
        self.assertFalse(rec.permission_blocked)
        # replace_labels runs 2 GraphQL calls (add + remove) => 7 total GraphQL calls
        self.assertEqual(len(recorded_mutations), 7)
        self.assertIn("removeBlockedBy", recorded_mutations[0][0])
        self.assertIn("addBlockedBy", recorded_mutations[1][0])
        self.assertEqual(recorded_mutations[2][1]["labelIds"], ["LA_blocked"])
        self.assertEqual(recorded_mutations[3][1]["labelIds"], ["LA_inprog"])
        self.assertIn("removeSubIssue", recorded_mutations[4][0])
        self.assertTrue(recorded_mutations[5][1]["replaceParent"])
        self.assertIn("addComment", recorded_mutations[6][0])

    def test_split_dry_run_and_apply_rejected_and_only_issue_merges(self) -> None:
        # FIX-1: split --dry-run / --apply across subcommand boundary MUST exit 2 before any I/O
        for argv in (
            ["--dry-run", "p1-edges", "--apply"],
            ["--apply", "p1-edges", "--dry-run"],
            ["--dry-run", "p0-blockers", "--apply"],
            ["--apply", "p3-hierarchy", "--dry-run"],
        ):
            stderr_buf = io.StringIO()
            with patch("sys.stderr", stderr_buf):
                with self.assertRaises(SystemExit) as ctx:
                    hygiene.build_parser().parse_args(argv)
            self.assertEqual(
                ctx.exception.code, 2, f"Expected parser exit 2 for {argv}"
            )

            stderr_buf2 = io.StringIO()
            with (
                patch("sys.stderr", stderr_buf2),
                self.assertRaises(SystemExit) as ctx2,
            ):
                hygiene.main(argv)
            self.assertEqual(ctx2.exception.code, 2, f"Expected main exit 2 for {argv}")

        # Merging --only-issue before AND after subcommand must not silently drop earlier values
        parsed = hygiene.build_parser().parse_args(
            ["--only-issue", "100", "p1-edges", "--only-issue", "200"]
        )
        self.assertEqual(parsed.only_issue, ["100", "200"])
        self.assertEqual(hygiene._parse_only_issues(parsed.only_issue), {100, 200})

    def test_mid_batch_remove_failure_blocks_step2_and_generic_cycles(self) -> None:
        from graph_hygiene.manifests import load_p0_p3_manifests
        from graph_hygiene.p1_edges import plan_p1_edges

        snap = GraphSnapshot.load_fixture(FIXTURE_PATH)
        manifest = load_p0_p3_manifests()
        now = datetime(2026, 11, 30, 8, 0, 0, tzinfo=UTC)

        # 1. P1.1 STEP 1 removeBlockedBy(6067, 6073) fails with RateLimitError ->
        #    STEP 2 addBlockedBy MUST NEVER be sent to client, and post_tarjan_cycles == []
        actions = plan_p1_edges(
            snap,
            manifest,
            now_utc=now,
            include_p1_1=True,
            confirm_inversion_flip=True,
            include_p1_2=False,
            include_p1_3=False,
            include_p1_4=False,
        )
        seen_ops: list[tuple[str, dict[str, object]]] = []
        call_num = 0

        def fail_first_remove_runner(
            cmd: list[str], *, input: str, **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            nonlocal call_num
            call_num += 1
            req = json.loads(input)
            seen_ops.append((req["query"], req["variables"]))
            if call_num == 1:
                body = json.dumps(
                    {
                        "errors": [
                            {
                                "type": "RATE_LIMITED",
                                "message": "API rate limit exceeded",
                            }
                        ]
                    }
                )
                return subprocess.CompletedProcess(cmd, 1, body, "rate limit")
            return subprocess.CompletedProcess(
                cmd, 0, json.dumps({"data": {"ok": True}}), ""
            )

        client = GitHubGraphQLClient(
            repo="developing-today/code", runner=fail_first_remove_runner
        )
        rec = run_plan(
            command="p1-edges",
            snapshot=snap,
            actions=actions,
            apply=True,
            client=client,
            batch_size=25,
            now_utc=now,
        )
        # ZERO addBlockedBy calls sent to GitHub!
        self.assertFalse(any("addBlockedBy" in q for q, _ in seen_ops))
        self.assertEqual(rec.post_tarjan_cycles, [])
        self.assertGreaterEqual(rec.counts.get("failed", 0), 6)
        step2_outcomes = [
            o for o in rec.outcomes if o.action.action_type == "add_blocked_by"
        ]
        self.assertEqual(len(step2_outcomes), 5)
        self.assertTrue(
            all(
                o.status == "failed" and o.error_type == "InversionGuardError"
                for o in step2_outcomes
            )
        )

        # 2. Generic (non-P1.1) remove+add reversal: if remove(6068, 6067) fails,
        #    runtime simulate_edge_batch blocks add(6067, 6068) with CycleViolationError!
        generic_calls: list[str] = []

        def fail_generic_remove(
            cmd: list[str], *, input: str, **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            req = json.loads(input)
            generic_calls.append(req["query"])
            return subprocess.CompletedProcess(
                cmd, 1, '{"errors":[{"message":"502 Bad Gateway"}]}', "502"
            )

        ok_safety = SafetyDecision(allowed=True, reason="ok")
        generic_actions = [
            PlannedAction(
                playbook_id="P1.X",
                action_type="remove_blocked_by",
                issue_number=6068,
                issue_id="I_6068",
                summary="remove 6068<-6067",
                params={
                    "blocked_issue": 6068,
                    "blocking_issue": 6067,
                    "blocked_issue_id": "I_6068",
                    "blocking_issue_id": "I_6067",
                },
                mutates=True,
                safety=ok_safety,
                phase=10,
            ),
            PlannedAction(
                playbook_id="P1.X",
                action_type="add_blocked_by",
                issue_number=6067,
                issue_id="I_6067",
                summary="add 6067<-6068",
                params={
                    "blocked_issue": 6067,
                    "blocking_issue": 6068,
                    "blocked_issue_id": "I_6067",
                    "blocking_issue_id": "I_6068",
                },
                mutates=True,
                safety=ok_safety,
                phase=20,
            ),
        ]
        generic_client = GitHubGraphQLClient(
            repo="developing-today/code", runner=fail_generic_remove
        )
        rec_gen = run_plan(
            command="p1-edges",
            snapshot=snap,
            actions=generic_actions,
            apply=True,
            client=generic_client,
            batch_size=25,
            now_utc=now,
        )
        self.assertEqual(len(generic_calls), 1)
        self.assertFalse(any("addBlockedBy" in q for q in generic_calls))
        add_out = next(
            o for o in rec_gen.outcomes if o.action.action_type == "add_blocked_by"
        )
        self.assertEqual(add_out.status, "failed")
        self.assertEqual(add_out.error_type, "CycleViolationError")
        self.assertEqual(rec_gen.post_tarjan_cycles, [])

    def test_executor_defense_in_depth_projectsv2_unknown_and_safety_none(self) -> None:
        from graph_hygiene.safety import ProjectsV2ForbiddenError, SafetyStopError

        snap = GraphSnapshot.load_fixture(FIXTURE_PATH)
        now = datetime(2026, 11, 30, 8, 0, 0, tzinfo=UTC)

        # 1. ProjectsV2 rejected in BOTH dry-run AND apply
        pv2_act = PlannedAction(
            playbook_id="Class-C",
            action_type="update_project_v2_field",
            issue_number=6284,
            issue_id="I_6284",
            summary="forbidden pv2",
            mutates=True,
            safety=SafetyDecision(allowed=True, reason="ok"),
        )
        with self.assertRaises(ProjectsV2ForbiddenError):
            run_plan(
                command="test",
                snapshot=snap,
                actions=[pv2_act],
                apply=False,
                now_utc=now,
            )
        with self.assertRaises(ProjectsV2ForbiddenError):
            run_plan(
                command="test",
                snapshot=snap,
                actions=[pv2_act],
                apply=True,
                now_utc=now,
            )

        # 2. Unknown mutating action_type rejected in BOTH dry-run AND apply
        unk_act = PlannedAction(
            playbook_id="X",
            action_type="delete_issue",
            issue_number=6284,
            issue_id="I_6284",
            summary="unknown action",
            mutates=True,
            safety=SafetyDecision(allowed=True, reason="ok"),
        )
        with self.assertRaises(SafetyStopError):
            run_plan(
                command="test",
                snapshot=snap,
                actions=[unk_act],
                apply=False,
                now_utc=now,
            )

        # 3. safety=None on held issue #20003 fails CLOSED as skipped_safety
        held_none_act = PlannedAction(
            playbook_id="P3.2",
            action_type="add_labels",
            issue_number=20003,
            issue_id="I_20003",
            summary="bypass attempt with safety=None",
            params={"add_labels": ["status/blocked"]},
            mutates=True,
            safety=None,
        )
        rec_held = run_plan(
            command="p3-hierarchy",
            snapshot=snap,
            actions=[held_none_act],
            apply=False,
            now_utc=now,
        )
        self.assertEqual(rec_held.counts.get("skipped_safety"), 1)
        self.assertEqual(rec_held.counts.get("dry_run", 0), 0)
        self.assertIsNotNone(held_none_act.safety)
        self.assertFalse(held_none_act.safety.allowed)  # type: ignore[union-attr]
        self.assertIn("held", held_none_act.safety.stop_labels)  # type: ignore[union-attr]

        # 4. safety=None on missing target issue fails CLOSED
        missing_act = PlannedAction(
            playbook_id="P3.2",
            action_type="add_comment",
            issue_number=999999,
            issue_id="I_MISSING",
            summary="missing target",
            params={"body": "hi"},
            mutates=True,
            safety=None,
        )
        rec_missing = run_plan(
            command="p0-audit",
            snapshot=snap,
            actions=[missing_act],
            apply=False,
            now_utc=now,
        )
        self.assertEqual(rec_missing.counts.get("skipped_safety"), 1)
        self.assertIn("missing_target_issue", missing_act.safety.violated_rules)  # type: ignore[union-attr]

        # 5. safety=None with held co-endpoint parent_issue fails CLOSED
        snap_co = GraphSnapshot.load_fixture(FIXTURE_PATH)
        snap_co.issues[10389].labels.append("held")
        co_act = PlannedAction(
            playbook_id="P3.1",
            action_type="add_sub_issue",
            issue_number=10390,
            issue_id="I_10390",
            summary="co-endpoint held",
            params={
                "parent_issue": 10389,
                "parent_issue_id": "I_10389",
                "sub_issue": 10390,
                "sub_issue_id": "I_10390",
            },
            mutates=True,
            safety=None,
        )
        rec_co = run_plan(
            command="p3-hierarchy",
            snapshot=snap_co,
            actions=[co_act],
            apply=False,
            now_utc=now,
        )
        self.assertEqual(rec_co.counts.get("skipped_safety"), 1)

    def test_executor_rechecks_predecided_actions_against_protected_co_endpoints(
        self,
    ) -> None:
        # Oracle: README guarantees 3+4 — PROPERTY: the executor never executes a
        # mutation whose co-endpoint carries a protected label, even when the action
        # arrives pre-decided (safety already set). Regression test for the #1184
        # defect shape: a remove_sub_issue whose safety was decided on the PARENT
        # only, targeting a CLOSED child carrying user/escalated (invisible to the
        # old open-only, safety=None-only co-endpoint re-check).
        now = datetime(2026, 11, 30, 8, 0, 0, tzinfo=UTC)
        snap = GraphSnapshot.load_fixture(FIXTURE_PATH)
        parent = snap.issues[1184]
        parent.sub_issues = [
            IssueRef(
                id=r.id,
                number=r.number,
                state=r.state,
                title=r.title,
                labels=["user/escalated"],
            )
            if r.number == 2001
            else r
            for r in parent.sub_issues
        ]

        def detach(child_num: int, child_id: str) -> PlannedAction:
            return PlannedAction(
                playbook_id="P3.1",
                action_type="remove_sub_issue",
                issue_number=1184,
                issue_id="I_1184",
                summary=f"pre-decided detach of #{child_num}",
                params={
                    "parent_issue": 1184,
                    "parent_issue_id": "I_1184",
                    "sub_issue": child_num,
                    "sub_issue_id": child_id,
                },
                mutates=True,
                safety=SafetyDecision(allowed=True, reason="decided on parent only"),
            )

        rec_protected = run_plan(
            command="p3-hierarchy",
            snapshot=snap,
            actions=[detach(2001, "I_2001")],
            apply=False,
            now_utc=now,
        )
        self.assertEqual(rec_protected.counts.get("skipped_safety"), 1)
        self.assertEqual(rec_protected.counts.get("dry_run", 0), 0)

        # Control: the unprotected sibling child still dry-runs clean.
        rec_control = run_plan(
            command="p3-hierarchy",
            snapshot=snap,
            actions=[detach(2002, "I_2002")],
            apply=False,
            now_utc=now,
        )
        self.assertEqual(rec_control.counts.get("dry_run"), 1)

        # The ONE legitimate override: a P1.1 flip step (operator-confirmed via
        # --confirm-inversion-flip) may act on user/escalated co-endpoints (#6073
        # carries user/escalated in the fixture); the re-check honors that provenance.
        p1_1_step = PlannedAction(
            playbook_id="P1.1",
            action_type="remove_blocked_by",
            issue_number=6067,
            issue_id="I_6067",
            summary="P1.1 STEP 1 confirmed flip remove",
            params={
                "blocked_issue": 6067,
                "blocking_issue": 6073,
                "blocked_issue_id": "I_6067",
                "blocking_issue_id": "I_6073",
                "step": 1,
            },
            mutates=True,
            safety=SafetyDecision(allowed=True, reason="confirmed inversion flip"),
        )
        rec_flip = run_plan(
            command="p1-edges",
            snapshot=snap,
            actions=[p1_1_step],
            apply=False,
            now_utc=now,
        )
        self.assertEqual(rec_flip.counts.get("dry_run"), 1)

        # ...but the same edge WITHOUT the P1.1 confirmed-step provenance is blocked.
        unconfirmed = PlannedAction(
            playbook_id="P1.3",
            action_type="remove_blocked_by",
            issue_number=6067,
            issue_id="I_6067",
            summary="unconfirmed remove against escalated endpoint",
            params={
                "blocked_issue": 6067,
                "blocking_issue": 6073,
                "blocked_issue_id": "I_6067",
                "blocking_issue_id": "I_6073",
            },
            mutates=True,
            safety=SafetyDecision(allowed=True, reason="decided elsewhere"),
        )
        rec_unconfirmed = run_plan(
            command="p1-edges",
            snapshot=snap,
            actions=[unconfirmed],
            apply=False,
            now_utc=now,
        )
        self.assertEqual(rec_unconfirmed.counts.get("skipped_safety"), 1)

    def test_ref_label_enrichment_feeds_planner_safety(self) -> None:
        # Oracle: the live snapshot must carry CLOSED endpoints' labels on their refs,
        # fetched via targeted label-only queries (nesting labels in the page query
        # exceeds GitHub's 500,000 possible-node limit). End-to-end: an enriched
        # user/escalated label on closed child #2001 excludes it from the #1184 plan.
        def fake_runner(
            cmd: list[str], *, input: str, **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            req = json.loads(input)
            query = req["query"]
            assert "i2001: issue(number: 2001)" in query
            payload = {
                "data": {
                    "repository": {
                        "i2001": {"labels": {"nodes": [{"name": "user/escalated"}]}},
                        "i2002": {"labels": {"nodes": []}},
                    }
                }
            }
            return subprocess.CompletedProcess(
                cmd, 0, stdout=json.dumps(payload), stderr=""
            )

        client = GitHubGraphQLClient(runner=fake_runner)
        labels = client.fetch_labels_for_numbers([2002, 2001, 2001])
        self.assertEqual(labels, {2001: ["user/escalated"], 2002: []})

        from graph_hygiene.models import IssueNode
        from graph_hygiene.p3_hierarchy import plan_p3_1_1184_cap

        snap = GraphSnapshot(
            repo="developing-today/code",
            captured_at_utc="2026-11-30T08:00:00Z",
            issues={
                1184: IssueNode(
                    id="I_1184",
                    number=1184,
                    title="Parent at cap",
                    state="OPEN",
                    updated_at="2026-11-29T12:00:00Z",
                    labels=["status/parked"],
                    sub_issues=[
                        IssueRef(id="I_2001", number=2001, state="CLOSED"),
                        IssueRef(id="I_2002", number=2002, state="CLOSED"),
                        IssueRef(id="I_1182", number=1182, state="OPEN"),
                    ],
                    sub_issues_total=3,
                    sub_issues_completed=2,
                ),
                1182: IssueNode(
                    id="I_1182",
                    number=1182,
                    title="Open child (full node)",
                    state="OPEN",
                    updated_at="2026-11-29T12:00:00Z",
                ),
            },
        )
        # Only ref-only endpoints are enrichment targets; #1182 is a full node.
        self.assertEqual(snap.referenced_numbers_not_in_snapshot(), [2001, 2002])
        self.assertEqual(snap.enrich_ref_labels(labels), 2)
        child2001 = next(r for r in snap.issues[1184].sub_issues if r.number == 2001)
        self.assertEqual(child2001.labels, ["user/escalated"])

        acts = plan_p3_1_1184_cap(
            snap, {}, now_utc=datetime(2026, 11, 30, 8, 0, 0, tzinfo=UTC)
        )
        detached = {
            a.params["sub_issue"] for a in acts if a.action_type == "remove_sub_issue"
        }
        self.assertEqual(detached, {2002})
        self.assertTrue(
            any(
                a.params.get("excluded_from_plan") and a.params.get("sub_issue") == 2001
                for a in acts
            )
        )

    def test_cli_returns_exit_5_on_non_403_failed_mutations(self) -> None:
        # FIX-8: non-403 RateLimitError during --apply must exit 5 (not 0)
        def runner_rl(
            cmd: list[str], **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            body = json.dumps(
                {
                    "errors": [
                        {"type": "RATE_LIMITED", "message": "API rate limit exceeded"}
                    ]
                }
            )
            return subprocess.CompletedProcess(cmd, 1, body, "rate limited")

        client_rl = GitHubGraphQLClient(repo="developing-today/code", runner=runner_rl)
        stdout_buf = io.StringIO()
        with patch("sys.stdout", stdout_buf):
            rc = hygiene.main(
                [
                    "p1-edges",
                    "--prune-closed",
                    "--only-issue",
                    "6284",
                    "--batch-size",
                    "1",
                    "--apply",
                    "--fixture",
                    str(FIXTURE_PATH),
                    "--now-utc",
                    "2026-11-30T08:00:00Z",
                ],
                client=client_rl,
            )
        self.assertEqual(rc, 5)

    def test_cli_handles_schema_invalid_fixtures_and_unwritable_audit_log_cleanly(
        self,
    ) -> None:
        # FIX-9: schema-invalid fixtures & unwritable --audit-log exit 5 cleanly (no traceback)
        with tempfile.TemporaryDirectory() as tmpdir:
            tmp = Path(tmpdir)
            for idx, bad_json in enumerate(
                ["[]", '{"issues": [{}]}', '{"issues": [null]}']
            ):
                f = tmp / f"bad_{idx}.json"
                f.write_text(bad_json, encoding="utf-8")
                stderr_buf = io.StringIO()
                with patch("sys.stderr", stderr_buf):
                    rc = hygiene.main(["verify-dag", "--fixture", str(f)])
                self.assertEqual(rc, 5, f"Expected rc=5 for bad fixture {bad_json}")
                self.assertIn("error:", stderr_buf.getvalue())

            # Unwritable --audit-log (pointing to existing directory)
            for subcmd in ("verify-dag", "p1-edges"):
                stderr_buf = io.StringIO()
                with patch("sys.stderr", stderr_buf):
                    rc = hygiene.main(
                        [
                            subcmd,
                            "--fixture",
                            str(FIXTURE_PATH),
                            "--now-utc",
                            "2026-11-30T08:00:00Z",
                            "--audit-log",
                            str(tmp),
                        ]
                    )
                self.assertEqual(
                    rc, 5, f"Expected rc=5 for unwritable --audit-log on {subcmd}"
                )
                self.assertIn("error:", stderr_buf.getvalue())

            # Malformed updated_at in fixture fails CLOSED as skipped_safety (exit 0, no crash)
            bad_date_fixture = tmp / "bad_date.json"
            bad_date_fixture.write_text(
                json.dumps(
                    {
                        "repo": "developing-today/code",
                        "labels": [
                            {"id": "LA_c_todo", "name": "status:to-do"},
                            {"id": "LA_triaged", "name": "status/triaged"},
                        ],
                        "issues": [
                            {
                                "id": "I_1",
                                "number": 1,
                                "title": "Bad timestamp",
                                "state": "OPEN",
                                "updated_at": "GARBAGE_DATE",
                                "labels": ["status:to-do"],
                            }
                        ],
                    }
                ),
                encoding="utf-8",
            )
            stdout_buf = io.StringIO()
            with patch("sys.stdout", stdout_buf):
                rc = hygiene.main(
                    [
                        "p3-hierarchy",
                        "--normalize-labels",
                        "--fixture",
                        str(bad_date_fixture),
                        "--now-utc",
                        "2026-11-30T08:00:00Z",
                        "--json",
                    ]
                )
            self.assertEqual(rc, 0)
            out = json.loads(stdout_buf.getvalue())
            self.assertEqual(out["counts"].get("skipped_safety"), 1)

    def test_graphql_client_cursor_cycles_timeouts_nullable_dicts_and_nondict_errors(
        self,
    ) -> None:
        from graph_hygiene.graphql_client import GraphQLError

        # FIX-12: non-dict errors on rc=0 MUST return GraphQLError (never None)
        _, err = classify_gh_error(
            0, '{"data": {"ok": true}, "errors": ["plain string error"]}', ""
        )
        self.assertIsInstance(err, GraphQLError)
        self.assertIn("plain string error", str(err))

        # FIX-6: TimeoutExpired and FileNotFoundError wrapped into GraphQLError
        def timeout_runner(
            *_args: object, **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            raise subprocess.TimeoutExpired(cmd=["gh"], timeout=60.0)

        def missing_bin_runner(
            *_args: object, **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            raise FileNotFoundError("No such file or directory: 'gh'")

        with self.assertRaises(GraphQLError):
            GitHubGraphQLClient(runner=timeout_runner).execute(
                "query { viewer { login } }"
            )
        with self.assertRaises(GraphQLError):
            GitHubGraphQLClient(runner=missing_bin_runner).execute(
                "query { viewer { login } }"
            )

        # Default subprocess.run receives timeout=timeout_seconds
        with patch("subprocess.run") as mock_run:
            mock_run.return_value = subprocess.CompletedProcess(
                ["gh"], 0, '{"data": {"ok": true}}', ""
            )
            c = GitHubGraphQLClient(timeout_seconds=42.5)
            c.execute("query { viewer { login } }")
            self.assertEqual(mock_run.call_args.kwargs.get("timeout"), 42.5)

        # FIX-5: Pagination cursor cycle / stuck cursor detection across ALL 4 loops
        def stuck_issues_runner(
            cmd: list[str], **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            payload = {
                "data": {
                    "repository": {
                        "issues": {
                            "pageInfo": {
                                "hasNextPage": True,
                                "endCursor": "STUCK_CURSOR",
                            },
                            "nodes": [],
                        }
                    }
                }
            }
            return subprocess.CompletedProcess(cmd, 0, json.dumps(payload), "")

        with self.assertRaises(GraphQLError) as ctx_i:
            GitHubGraphQLClient(runner=stuck_issues_runner).fetch_open_issues()
        self.assertIn("Pagination cursor cycle detected", str(ctx_i.exception))

        label_cursors = iter(["C1", "C2", "C1"])

        def cyclic_labels_runner(
            cmd: list[str], **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            payload = {
                "data": {
                    "repository": {
                        "labels": {
                            "pageInfo": {
                                "hasNextPage": True,
                                "endCursor": next(label_cursors),
                            },
                            "nodes": [],
                        }
                    }
                }
            }
            return subprocess.CompletedProcess(cmd, 0, json.dumps(payload), "")

        with self.assertRaises(GraphQLError) as ctx_l:
            GitHubGraphQLClient(runner=cyclic_labels_runner).fetch_all_labels()
        self.assertIn("Pagination cursor cycle detected", str(ctx_l.exception))

        def stuck_prs_runner(
            cmd: list[str], **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            payload = {
                "data": {
                    "repository": {
                        "pullRequests": {
                            "pageInfo": {"hasNextPage": True, "endCursor": "PR_STUCK"},
                            "nodes": [],
                        }
                    }
                }
            }
            return subprocess.CompletedProcess(cmd, 0, json.dumps(payload), "")

        with self.assertRaises(GraphQLError) as ctx_p:
            GitHubGraphQLClient(runner=stuck_prs_runner).fetch_open_pull_requests()
        self.assertIn("Pagination cursor cycle detected", str(ctx_p.exception))

        def stuck_inner_runner(
            cmd: list[str], **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            payload = {
                "data": {
                    "repository": {
                        "issue": {
                            "blockedBy": {
                                "pageInfo": {
                                    "hasNextPage": True,
                                    "endCursor": "C_LOOP",
                                },
                                "nodes": [],
                            }
                        }
                    }
                }
            }
            return subprocess.CompletedProcess(cmd, 0, json.dumps(payload), "")

        with self.assertRaises(GraphQLError) as ctx_in:
            GitHubGraphQLClient(runner=stuck_inner_runner)._paginate_inner_connection(
                1, "blockedBy", "C_LOOP"
            )
        self.assertIn("Pagination cursor cycle detected", str(ctx_in.exception))

        # FIX-10: Nullable inner dict fields ({"number": null}, subIssuesSummary: {"total": null})
        c_null = GitHubGraphQLClient(runner=stuck_issues_runner)
        node = c_null._parse_issue_node(
            {
                "id": "I_77",
                "number": 77,
                "title": "Nullable traps",
                "state": "OPEN",
                "updatedAt": "2026-11-29T12:00:00Z",
                "parent": {"number": None},
                "blockedBy": {
                    "nodes": [
                        {"number": None},
                        {"id": "I_2", "number": 2, "state": "OPEN"},
                    ]
                },
                "blocking": {"nodes": [{"number": None}]},
                "subIssues": {"nodes": [{"number": None}]},
                "subIssuesSummary": {"total": None, "completed": None},
                "issueDependenciesSummary": {
                    "blockedBy": None,
                    "blocking": None,
                    "totalBlockedBy": None,
                    "totalBlocking": None,
                },
            }
        )
        self.assertIsNone(node.parent)
        self.assertEqual([b.number for b in node.blocked_by], [2])
        self.assertEqual(node.sub_issues_total, 0)
        self.assertEqual(node.deps_open_blocked_by, 1)

    def test_cli_live_p0_audit_fetches_8581_comments_for_idempotency(self) -> None:
        from graph_hygiene.p0_audit import P0_4_DECISION_MARKER

        fetched_comment_queries: list[str] = []

        def fake_live_runner(
            cmd: list[str], *, input: str, **_kwargs: object
        ) -> subprocess.CompletedProcess[str]:
            req = json.loads(input)
            query = req["query"]
            if "issues(states: [OPEN]" in query:
                payload = {
                    "data": {
                        "repository": {
                            "issues": {
                                "pageInfo": {"hasNextPage": False, "endCursor": None},
                                "nodes": [
                                    {
                                        "id": "I_8581",
                                        "number": 8581,
                                        "title": "Parked root",
                                        "state": "OPEN",
                                        "updatedAt": "2026-11-29T12:00:00Z",
                                        "labels": {
                                            "pageInfo": {"hasNextPage": False},
                                            "nodes": [
                                                {"id": "LA_p", "name": "status/parked"}
                                            ],
                                        },
                                        "blockedBy": {
                                            "pageInfo": {"hasNextPage": False},
                                            "nodes": [],
                                        },
                                        "blocking": {
                                            "pageInfo": {"hasNextPage": False},
                                            "nodes": [],
                                        },
                                        "parent": None,
                                        "subIssues": {
                                            "pageInfo": {"hasNextPage": False},
                                            "nodes": [],
                                        },
                                    }
                                ],
                            }
                        }
                    }
                }
            elif "labels(first: 100, after: $endCursor)" in query:
                payload = {
                    "data": {
                        "repository": {
                            "labels": {"pageInfo": {"hasNextPage": False}, "nodes": []}
                        }
                    }
                }
            elif "pullRequests(states: [OPEN]" in query:
                payload = {
                    "data": {
                        "repository": {
                            "pullRequests": {
                                "pageInfo": {"hasNextPage": False},
                                "nodes": [],
                            }
                        }
                    }
                }
            elif "comments(last:" in query:
                fetched_comment_queries.append(query)
                payload = {
                    "data": {
                        "repository": {
                            "i8581": {
                                "comments": {
                                    "nodes": [
                                        {
                                            "id": "C_8581",
                                            "createdAt": "2026-11-30T07:00:00Z",
                                            "body": f"### {P0_4_DECISION_MARKER}\n\nAlready posted.",
                                            "author": {"login": "dezren39"},
                                        }
                                    ]
                                }
                            }
                        }
                    }
                }
            else:
                raise AssertionError(f"Unexpected query: {query}")
            return subprocess.CompletedProcess(cmd, 0, json.dumps(payload), "")

        live_client = GitHubGraphQLClient(
            repo="developing-today/code", runner=fake_live_runner
        )
        stdout_buf = io.StringIO()
        with patch("sys.stdout", stdout_buf):
            rc = hygiene.main(
                [
                    "p0-audit",
                    "--post-decision-comment",
                    "--only-issue",
                    "8581",
                    "--dry-run",
                    "--now-utc",
                    "2026-11-30T08:00:00Z",
                    "--json",
                ],
                client=live_client,
            )
        self.assertEqual(rc, 0)
        self.assertEqual(len(fetched_comment_queries), 1)
        out = json.loads(stdout_buf.getvalue())
        self.assertEqual(out["counts"].get("dry_run", 0), 0)
        self.assertEqual(out["counts"].get("audit_only"), 1)
        self.assertTrue(out["outcomes"][0]["action"]["params"].get("already_posted"))


if __name__ == "__main__":
    unittest.main()
