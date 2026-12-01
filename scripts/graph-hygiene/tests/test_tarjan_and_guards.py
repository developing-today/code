"""Unit tests for Tarjan SCC cycle verifier, Lab inversion abort guard, and safety policies.

Test oracle: mathematical SCC/cycle invariants on synthetic graphs and policy invariants
from doc/agents/label-taxonomy.md and doc/agents/priority-model.md.
"""

from __future__ import annotations

from datetime import datetime, timedelta, timezone
from pathlib import Path
import sys
import unittest

_ROOT = Path(__file__).resolve().parent.parent
if str(_ROOT) not in sys.path:
    sys.path.insert(0, str(_ROOT))

from graph_hygiene.models import IssueNode
from graph_hygiene.safety import (
    HARD_SAFETY_STOPS,
    ProjectsV2ForbiddenError,
    SafetyStopError,
    combine_safety_decisions,
    evaluate_issue_safety,
    reject_projects_v2_operation,
    validate_batch_size,
    validate_cooldown_minutes,
    validate_label_mutation,
)
from graph_hygiene.tarjan import (
    CycleViolationError,
    InversionGuardError,
    build_adjacency_from_edges,
    check_lab_inversion_guard,
    find_cycles,
    simulate_edge_batch,
    verify_zero_cycles,
)


class TestTarjanAndInversionGuard(unittest.TestCase):
    def test_clean_dag_has_zero_cycles(self) -> None:
        adj = {1: {2, 3}, 2: {4}, 3: {4}, 4: set()}
        self.assertEqual(find_cycles(adj), [])
        verify_zero_cycles(adj)

    def test_two_node_cycle_detected(self) -> None:
        adj = {6067: {6073}, 6073: {6067}}
        cycles = find_cycles(adj)
        self.assertEqual(cycles, [[6067, 6073]])
        with self.assertRaises(CycleViolationError) as ctx:
            verify_zero_cycles(adj, context="2-node test")
        self.assertEqual(ctx.exception.cycles, [[6067, 6073]])

    def test_three_node_cycle_detected(self) -> None:
        adj = {6073: {6067}, 6067: {6068}, 6068: {6073}, 9999: {6073}}
        cycles = find_cycles(adj)
        self.assertEqual(cycles, [[6067, 6068, 6073]])

    def test_self_loop_detected(self) -> None:
        adj = {10: {10}, 11: {12}, 12: set()}
        cycles = find_cycles(adj)
        self.assertEqual(cycles, [[10, 10]])
        with self.assertRaises(CycleViolationError):
            verify_zero_cycles(adj)

    def test_multiple_disconnected_cycles_detected(self) -> None:
        adj = {1: {2}, 2: {1}, 5: {6}, 6: {7}, 7: {5}, 10: {10}, 20: {21}}
        cycles = find_cycles(adj)
        self.assertEqual(cycles, [[1, 2], [5, 6, 7], [10, 10]])

    def test_iterative_handles_deep_chain_without_recursion_error(self) -> None:
        # >1500 nodes exceeds default Python recursion limit (1000) if recursive
        depth = 1600
        adj = {i: {i + 1} for i in range(depth)}
        adj[depth] = set()
        self.assertEqual(find_cycles(adj), [])

    def test_lab_inversion_guard_aborts_if_inverted_edges_remain(self) -> None:
        current = {(6067, 6073), (6067, 6074), (6067, 6075), (6068, 6067)}
        with self.assertRaises(InversionGuardError) as ctx:
            check_lab_inversion_guard(current, proposed_adds={(6073, 6067)})
        self.assertIn((6067, 6073), ctx.exception.existing_inverted_edges)
        self.assertEqual(ctx.exception.blocked_proposed_edges, [(6073, 6067)])

        with self.assertRaises(InversionGuardError):
            simulate_edge_batch(
                current,
                nodes=[6067, 6068, 6073, 6074, 6075],
                add_edges=[(6073, 6068)],
            )

    def test_lab_inversion_guard_passes_when_inverted_edges_removed_first(self) -> None:
        current = {(6067, 6073), (6067, 6074), (6067, 6075), (6068, 6067)}
        removes = [(6067, 6073), (6067, 6074), (6067, 6075)]
        adds = [(6073, 6067), (6073, 6068), (6074, 6073), (6075, 6073), (6075, 6074)]
        pre, post = simulate_edge_batch(
            current,
            nodes=[6067, 6068, 6073, 6074, 6075],
            remove_edges=removes,
            add_edges=adds,
        )
        self.assertEqual(pre, [])
        self.assertEqual(post, [])

    def test_simulate_edge_batch_rejects_new_synthetic_cycle_and_self_loop(
        self,
    ) -> None:
        current = {(2, 1), (3, 2)}  # 1 -> 2 -> 3
        with self.assertRaises(CycleViolationError):
            simulate_edge_batch(current, nodes=[1, 2, 3], add_edges=[(1, 3)])
        with self.assertRaises(CycleViolationError):
            simulate_edge_batch(current, nodes=[1, 2, 3], add_edges=[(2, 2)])

    def test_build_adjacency_direction_semantics(self) -> None:
        # (blocked=14943, blocker=14942) => 14942 -> 14943
        adj = build_adjacency_from_edges([14942, 14943], [(14943, 14942)])
        self.assertEqual(adj[14942], {14943})
        self.assertEqual(adj[14943], set())


class TestSafetyGuards(unittest.TestCase):
    def setUp(self) -> None:
        self.now = datetime(2026, 11, 30, 8, 0, 0, tzinfo=timezone.utc)

    def _make_issue(
        self, labels: list[str], updated_at: str = "2026-11-29T12:00:00Z"
    ) -> IssueNode:
        return IssueNode(
            id="I_1",
            number=1,
            title="Test",
            state="OPEN",
            updated_at=updated_at,
            labels=labels,
        )

    def test_all_five_hard_safety_stops_block_mutation(self) -> None:
        self.assertEqual(
            HARD_SAFETY_STOPS,
            frozenset(
                {
                    "held",
                    "user/owned",
                    "do-not-merge",
                    "do-not-auto-edit",
                    "user/escalated",
                }
            ),
        )
        for stop_label in HARD_SAFETY_STOPS:
            issue = self._make_issue([stop_label])
            dec = evaluate_issue_safety(
                issue, "add_labels", now_utc=self.now, add_labels=["status/blocked"]
            )
            self.assertFalse(dec.allowed, f"Expected {stop_label} to block mutation")
            self.assertIn("hard_safety_stop", dec.violated_rules)
            self.assertIn(stop_label, dec.stop_labels)

    def test_user_escalated_override_never_overrides_absolute_stops(self) -> None:
        esc = self._make_issue(["user/escalated"])
        self.assertTrue(
            evaluate_issue_safety(
                esc,
                "remove_blocked_by",
                now_utc=self.now,
                allow_user_escalated_override=True,
            ).allowed
        )
        for abs_stop in ("held", "user/owned", "do-not-merge", "do-not-auto-edit"):
            both = self._make_issue(["user/escalated", abs_stop])
            dec = evaluate_issue_safety(
                both,
                "remove_blocked_by",
                now_utc=self.now,
                allow_user_escalated_override=True,
            )
            self.assertFalse(dec.allowed)

    def test_user_review_blocks_mutations_and_never_allows_close(self) -> None:
        issue = self._make_issue(["user/review"])
        dec_lbl = evaluate_issue_safety(
            issue, "add_labels", now_utc=self.now, add_labels=["status/blocked"]
        )
        self.assertFalse(dec_lbl.allowed)
        self.assertIn("user_review_guard", dec_lbl.violated_rules)

        dec_close = evaluate_issue_safety(
            issue,
            "close_issue",
            now_utc=self.now,
            allow_user_review_non_destructive=True,
        )
        self.assertFalse(dec_close.allowed)
        self.assertIn("user_review_no_autoclose", dec_close.violated_rules)

    def test_queue_prefix_mutations_strictly_forbidden(self) -> None:
        for lbl in (
            "queue/blocked",
            "queue/queued",
            "queue/claimed",
            "queue/parked",
            "queue/in-progress",
        ):
            with self.assertRaises(SafetyStopError):
                validate_label_mutation(add_labels=[lbl])
            with self.assertRaises(SafetyStopError):
                validate_label_mutation(remove_labels=[lbl])

    def test_priority_expedite_and_nonexistent_status_forbidden(self) -> None:
        for bad_add in (
            "priority/medium",
            "priority/very-high",
            "priority/high",
            "expedite",
            "status/waiting-ci",
            "status/stale",
            "status/in_progress",
            "status:to-do",
        ):
            with self.assertRaises(
                SafetyStopError, msg=f"Expected failure for adding {bad_add}"
            ):
                validate_label_mutation(add_labels=[bad_add])

        for bad_rem in ("priority/high", "priority/critical", "expedite"):
            with self.assertRaises(
                SafetyStopError, msg=f"Expected failure for removing {bad_rem}"
            ):
                validate_label_mutation(remove_labels=[bad_rem])

    def test_projects_v2_explicitly_rejected(self) -> None:
        with self.assertRaises(ProjectsV2ForbiddenError):
            reject_projects_v2_operation("updateProjectV2ItemFieldValue")

    def test_cooldown_15m_boundary(self) -> None:
        # 14m 59s ago -> blocked
        t_inside = (
            (self.now - timedelta(minutes=14, seconds=59))
            .isoformat()
            .replace("+00:00", "Z")
        )
        dec_inside = evaluate_issue_safety(
            self._make_issue([], t_inside), "remove_blocked_by", now_utc=self.now
        )
        self.assertFalse(dec_inside.allowed)
        self.assertTrue(any("cooldown_active" in r for r in dec_inside.violated_rules))

        # Exactly 15m 00s ago -> allowed
        t_exact = (self.now - timedelta(minutes=15)).isoformat().replace("+00:00", "Z")
        dec_exact = evaluate_issue_safety(
            self._make_issue([], t_exact), "remove_blocked_by", now_utc=self.now
        )
        self.assertTrue(dec_exact.allowed)

    def test_batch_size_and_cooldown_validation(self) -> None:
        self.assertEqual(validate_batch_size(1), 1)
        self.assertEqual(validate_batch_size(25), 25)
        for invalid in (0, -5, 26, 100, True):
            with self.assertRaises(ValueError):
                validate_batch_size(invalid)  # type: ignore[arg-type]

        self.assertEqual(validate_cooldown_minutes(0), 0)
        self.assertEqual(validate_cooldown_minutes(15), 15)
        with self.assertRaises(ValueError):
            validate_cooldown_minutes(-1)

    def test_case_and_whitespace_label_bypass_rejected(self) -> None:
        # Even with known_repo_labels=None, mixed-case & whitespace variants MUST fail closed
        for bad_lbl in (
            "QUEUE/blocked",
            "Queue/parked",
            " queue/queued",
            "queue/blocked ",
            "PRIORITY/medium",
            "Priority/high",
            "Expedite",
            "STATUS/stale",
            "STATUS/blocked",
            "Status:to-do",
            " status/blocked",
            "",
        ):
            with self.assertRaises(
                SafetyStopError, msg=f"Expected rejection for adding {bad_lbl!r}"
            ):
                validate_label_mutation(add_labels=[bad_lbl], known_repo_labels=None)

        for bad_rem in (
            "QUEUE/blocked",
            " queue/queued",
            "Priority/high",
            "Expedite",
            "",
        ):
            with self.assertRaises(
                SafetyStopError, msg=f"Expected rejection for removing {bad_rem!r}"
            ):
                validate_label_mutation(remove_labels=[bad_rem], known_repo_labels=None)

    def test_malformed_or_empty_updated_at_fails_closed(self) -> None:
        for bad_ts in ("", "   ", "not-a-timestamp", "GARBAGE_DATE"):
            issue = self._make_issue([], updated_at=bad_ts)
            dec = evaluate_issue_safety(issue, "remove_blocked_by", now_utc=self.now)
            self.assertFalse(
                dec.allowed, f"Expected fail-closed for updated_at={bad_ts!r}"
            )
            self.assertIn("cooldown_invalid_updated_at", dec.violated_rules)

        # IssueNode.from_dict must NOT substitute a default old timestamp when updated_at is empty/missing
        node_empty = IssueNode.from_dict({"number": 10, "updated_at": ""})
        self.assertEqual(node_empty.updated_at, "")
        dec_empty = evaluate_issue_safety(
            node_empty, "add_labels", now_utc=self.now, add_labels=["status/blocked"]
        )
        self.assertFalse(dec_empty.allowed)
        self.assertIn("cooldown_invalid_updated_at", dec_empty.violated_rules)

        node_missing = IssueNode.from_dict({"number": 11})
        self.assertEqual(node_missing.updated_at, "")
        dec_missing = evaluate_issue_safety(
            node_missing, "add_labels", now_utc=self.now, add_labels=["status/blocked"]
        )
        self.assertFalse(dec_missing.allowed)
        self.assertIn("cooldown_invalid_updated_at", dec_missing.violated_rules)

    def test_combine_safety_decisions_and_user_review_stop_label_precision(
        self,
    ) -> None:
        ok = evaluate_issue_safety(
            self._make_issue([]), "add_blocked_by", now_utc=self.now
        )
        held = evaluate_issue_safety(
            self._make_issue(["held"]), "add_blocked_by", now_utc=self.now
        )
        owned = evaluate_issue_safety(
            self._make_issue(["user/owned"]), "add_blocked_by", now_utc=self.now
        )

        self.assertTrue(combine_safety_decisions(ok, ok).allowed)
        combined = combine_safety_decisions(ok, held, owned)
        self.assertFalse(combined.allowed)
        self.assertEqual(combined.stop_labels, ["held", "user/owned"])
        self.assertIn("hard_safety_stop", combined.violated_rules)

        # When allow_user_review_non_destructive=True and only cooldown fires,
        # stop_labels MUST NOT spuriously include "user/review"
        t_recent = (self.now - timedelta(minutes=5)).isoformat().replace("+00:00", "Z")
        rev_recent = self._make_issue(["user/review"], updated_at=t_recent)
        dec = evaluate_issue_safety(
            rev_recent,
            "add_comment",
            now_utc=self.now,
            allow_user_review_non_destructive=True,
        )
        self.assertFalse(dec.allowed)
        self.assertTrue(any("cooldown_active" in r for r in dec.violated_rules))
        self.assertNotIn("user/review", dec.stop_labels)


if __name__ == "__main__":
    unittest.main()
