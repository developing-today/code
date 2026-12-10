"""Unit tests for P1.1-P1.4 DAG integrity, P3.1-P3.2 hierarchy/taxonomy, and Class [C] ledger.

Test oracle: sample_graph.json fixture, P0-P3 manifest schema, and Class [C] ledger counts.
"""

from __future__ import annotations

import sys
import unittest
from datetime import UTC, datetime
from pathlib import Path

_ROOT = Path(__file__).resolve().parent.parent
if str(_ROOT) not in sys.path:
    sys.path.insert(0, str(_ROOT))

from graph_hygiene.manifests import load_class_c_ledger, load_p0_p3_manifests
from graph_hygiene.models import GraphSnapshot, IssueNode, IssueRef
from graph_hygiene.p1_edges import plan_p1_1, plan_p1_2, plan_p1_3, plan_p1_4
from graph_hygiene.p3_hierarchy import (
    plan_p3_1_1184_cap,
    plan_p3_1_closed_parents,
    plan_p3_1_design_mill,
    plan_p3_2_legacy_labels,
    plan_p3_2_multi_status_collisions,
    plan_p3_2_queue_contradictions,
    plan_p3_2_stale_draft_prs,
)
from graph_hygiene.tarjan import InversionGuardError

FIXTURE_PATH = Path(__file__).resolve().parent / "fixtures" / "sample_graph.json"


class TestP1AndP3Modules(unittest.TestCase):
    def setUp(self) -> None:
        self.snapshot = GraphSnapshot.load_fixture(FIXTURE_PATH)
        self.manifest = load_p0_p3_manifests()
        self.now = datetime(2026, 11, 30, 8, 0, 0, tzinfo=UTC)

    def test_p1_1_requires_confirm_and_orders_removes_before_adds(self) -> None:
        # Without --confirm-inversion-flip -> audit_only
        acts_unconfirmed, rems, adds = plan_p1_1(
            self.snapshot, self.manifest, now_utc=self.now
        )
        self.assertEqual(len(acts_unconfirmed), 1)
        self.assertFalse(acts_unconfirmed[0].mutates)
        self.assertEqual(rems, set())
        self.assertEqual(adds, set())

        # With --confirm-inversion-flip -> 3 STEP 1 removes (phase 10) + 5 STEP 2 adds (phase 20)
        acts_confirmed, rems2, adds2 = plan_p1_1(
            self.snapshot, self.manifest, now_utc=self.now, confirm_inversion_flip=True
        )
        step1 = [a for a in acts_confirmed if a.action_type == "remove_blocked_by"]
        step2 = [a for a in acts_confirmed if a.action_type == "add_blocked_by"]
        self.assertEqual(len(step1), 3)
        self.assertEqual(len(step2), 5)
        self.assertTrue(all(a.phase < min(b.phase for b in step2) for a in step1))
        self.assertEqual(len(rems2), 3)
        self.assertEqual(len(adds2), 5)

    def test_p1_2_prunes_closed_blockers_including_6284(self) -> None:
        acts = plan_p1_2(self.snapshot, now_utc=self.now)
        pairs = {(a.params["blocked_issue"], a.params["blocking_issue"]) for a in acts}
        self.assertIn((6284, 10695), pairs)
        self.assertIn((10155, 9084), pairs)
        self.assertIn((14403, 14400), pairs)

        a6284 = next(a for a in acts if a.issue_number == 6284)
        self.assertTrue(a6284.safety.allowed)  # type: ignore[union-attr]

    def test_p1_3_wires_book_gates_holds_inversions_and_aborts_on_forced_inversion(
        self,
    ) -> None:
        acts = plan_p1_3(self.snapshot, self.manifest, now_utc=self.now)
        added_pairs = {
            (a.params["blocked_issue"], a.params["blocking_issue"])
            for a in acts
            if a.action_type == "add_blocked_by"
        }
        # All 3 open book gates wired in exact (blocked, blocker) polarity
        self.assertIn((13107, 13105), added_pairs)
        self.assertIn((11757, 11754), added_pairs)
        self.assertIn((10697, 1086), added_pairs)
        # Closed book gate #15397 -> #9963 skipped
        self.assertNotIn((15397, 9963), added_pairs)
        # Inversions held by default while #6067 <- #6073 still live
        self.assertNotIn((6073, 6067), added_pairs)
        self.assertNotIn((6073, 6068), added_pairs)
        # All 7 Appendix E.2 cross-repo records emitted cleanly
        xrepo = [a for a in acts if a.params.get("cross_repo")]
        self.assertEqual(len(xrepo), 7)

        # Forcing include_inversions=True while inverted edges remain MUST hard-abort!
        with self.assertRaises(InversionGuardError):
            plan_p1_3(
                self.snapshot, self.manifest, now_utc=self.now, include_inversions=True
            )

    def test_p1_4_labels_9366_and_skips_1400_and_in_progress(self) -> None:
        acts = plan_p1_4(self.snapshot, self.manifest, now_utc=self.now)
        mut_nums = {a.issue_number for a in acts if a.mutates}
        self.assertIn(9366, mut_nums)
        self.assertNotIn(1400, mut_nums)
        self.assertNotIn(5203, mut_nums)  # deferred to P0.6

    def test_p3_1_1184_detaches_only_closed_sub_issues(self) -> None:
        acts = plan_p3_1_1184_cap(self.snapshot, self.manifest, now_utc=self.now)
        detached = {
            a.params["sub_issue"] for a in acts if a.action_type == "remove_sub_issue"
        }
        self.assertEqual(detached, {2001, 2002})
        # NEVER detaches OPEN sub-issues!
        self.assertNotIn(1182, detached)
        self.assertNotIn(1224, detached)

    def test_p3_1_closed_parents_and_design_mill_replace_parent(self) -> None:
        cp_acts = plan_p3_1_closed_parents(
            self.snapshot, self.manifest, now_utc=self.now
        )
        a10155 = next(a for a in cp_acts if a.issue_number == 10155)
        self.assertFalse(a10155.mutates)
        self.assertEqual(a10155.params["closed_parent"], 9136)

        # When reparent_targets is configured, plans atomic replaceParent=True
        custom_manifest = {"p3_1": {"reparent_targets": {"9136": 10389}}}
        reparent_acts = plan_p3_1_closed_parents(
            self.snapshot, custom_manifest, now_utc=self.now
        )
        r10155 = next(a for a in reparent_acts if a.issue_number == 10155)
        self.assertEqual(r10155.action_type, "add_sub_issue")
        self.assertTrue(r10155.params["replace_parent"])
        self.assertEqual(r10155.params["parent_issue"], 10389)

        # Design Mill #10390 -> #10389
        dm_acts = plan_p3_1_design_mill(self.snapshot, self.manifest, now_utc=self.now)
        self.assertEqual(len(dm_acts), 1)
        self.assertEqual(dm_acts[0].params["parent_issue"], 10389)
        self.assertEqual(dm_acts[0].params["sub_issue"], 10390)
        self.assertTrue(dm_acts[0].params["replace_parent"])

    def test_p3_2_legacy_labels_collisions_queue_contradictions_and_draft_prs(
        self,
    ) -> None:
        leg_acts = plan_p3_2_legacy_labels(self.snapshot, now_utc=self.now)
        by_num = {a.issue_number: a for a in leg_acts}

        # #9434 has only status:in-review -> replaces with status/in-review
        self.assertEqual(by_num[9434].params["remove_labels"], ["status:in-review"])
        self.assertEqual(by_num[9434].params["add_labels"], ["status/in-review"])

        # #20001 ALREADY has status/triaged & status/ready -> removes status:to-do WITHOUT adding!
        self.assertEqual(by_num[20001].action_type, "remove_labels")
        self.assertEqual(by_num[20001].params["add_labels"], [])

        # #20003 has `held` -> skipped by safety
        self.assertFalse(by_num[20003].safety.allowed)  # type: ignore[union-attr]

        # Multi-status collision on #20001 -> keeps status/ready, removes status/triaged
        col_acts = plan_p3_2_multi_status_collisions(self.snapshot, now_utc=self.now)
        c20001 = next(a for a in col_acts if a.issue_number == 20001)
        self.assertEqual(c20001.params["keep_label"], "status/ready")
        self.assertEqual(c20001.params["remove_labels"], ["status/triaged"])

        # Queue vs status contradiction on #20002 -> NEVER mutates queue/blocked
        q_acts = plan_p3_2_queue_contradictions(self.snapshot, now_utc=self.now)
        q20002 = [a for a in q_acts if a.issue_number == 20002]
        self.assertTrue(
            any(a.action_type == "monitor_reconcile_needed" for a in q20002)
        )
        for a in q_acts:
            for lbl in (
                *(a.params.get("add_labels") or ()),
                *(a.params.get("remove_labels") or ()),
            ):
                self.assertFalse(lbl.startswith("queue/"))

        # Stale draft PRs #14826 & #13371
        pr_acts = plan_p3_2_stale_draft_prs(self.snapshot, self.manifest)
        self.assertEqual({a.issue_number for a in pr_acts}, {14826, 13371})
        self.assertTrue(all(not a.mutates for a in pr_acts))

    def test_idempotency_on_clean_snapshot(self) -> None:
        clean = GraphSnapshot(
            repo="developing-today/code",
            captured_at_utc="2026-11-30T08:00:00Z",
            issues={
                1: IssueNode(
                    id="I_1",
                    number=1,
                    title="Clean",
                    state="OPEN",
                    updated_at="2026-11-29T12:00:00Z",
                    labels=["status/triaged"],
                )
            },
        )
        self.assertEqual(plan_p1_2(clean, now_utc=self.now), [])
        self.assertEqual(plan_p1_4(clean, self.manifest, now_utc=self.now), [])
        self.assertEqual(plan_p3_2_legacy_labels(clean, now_utc=self.now), [])
        self.assertEqual(plan_p3_2_multi_status_collisions(clean, now_utc=self.now), [])
        self.assertEqual(plan_p3_2_queue_contradictions(clean, now_utc=self.now), [])

    def test_class_c_ledger_completeness(self) -> None:
        ledger = load_class_c_ledger()
        self.assertEqual(len(ledger["d5_a_gates"]), 58)
        self.assertEqual(len(ledger["shipped_tracking_homes"]), 20)
        self.assertEqual(len(ledger["external_boundaries"]), 3)
        self.assertEqual(len(ledger["held_do_not_merge_prs"]), 10)
        d5_nums = {int(e["issue"]) for e in ledger["d5_a_gates"]}
        self.assertEqual(len(d5_nums), 58)
        self.assertIn(9060, d5_nums)
        self.assertIn(194, d5_nums)
        self.assertIn(15533, d5_nums)
        boundary_ids = {b["id"] for b in ledger["external_boundaries"]}
        self.assertEqual(
            boundary_ids,
            {"r2-secret-sync-16050", "private-hatch-personal", "github-projects-v2"},
        )

    def test_p1_1_evaluates_safety_on_both_endpoints_and_guards_step2(self) -> None:
        # 1. Putting `held` on #6073 blocks STEP 1 remove(6067, 6073) and triggers InversionGuardError
        snap1 = GraphSnapshot.load_fixture(FIXTURE_PATH)
        snap1.issues[6073].labels.append("held")
        with self.assertRaises(InversionGuardError):
            plan_p1_1(
                snap1, self.manifest, now_utc=self.now, confirm_inversion_flip=True
            )

        # 2. Putting `held` on #6068 blocks STEP 2 add(6073, 6068) via r_issue safety check
        snap2 = GraphSnapshot.load_fixture(FIXTURE_PATH)
        snap2.issues[6068].labels.append("held")
        acts, _, adds = plan_p1_1(
            snap2, self.manifest, now_utc=self.now, confirm_inversion_flip=True
        )
        add_6073_6068 = next(
            a
            for a in acts
            if a.action_type == "add_blocked_by"
            and a.params["blocked_issue"] == 6073
            and a.params["blocking_issue"] == 6068
        )
        self.assertFalse(add_6073_6068.safety.allowed)  # type: ignore[union-attr]
        self.assertIn("held", add_6073_6068.safety.stop_labels)  # type: ignore[union-attr]
        self.assertNotIn((6073, 6068), adds)

    def test_p1_3_evaluates_safety_on_blocker_endpoint(self) -> None:
        from graph_hygiene.safety import HARD_SAFETY_STOPS

        for stop_label in sorted(HARD_SAFETY_STOPS):
            snap = GraphSnapshot.load_fixture(FIXTURE_PATH)
            snap.issues[13105].labels.append(stop_label)
            acts = plan_p1_3(snap, self.manifest, now_utc=self.now)
            act = next(
                a
                for a in acts
                if a.action_type == "add_blocked_by"
                and a.params["blocked_issue"] == 13107
                and a.params["blocking_issue"] == 13105
            )
            self.assertFalse(
                act.safety.allowed,  # type: ignore[union-attr]
                f"Expected blocker #13105 wearing {stop_label} to block P1.3 edge",
            )
            self.assertIn(stop_label, act.safety.stop_labels)  # type: ignore[union-attr]

    def test_p3_1_evaluates_safety_on_target_parent_and_open_old_parent(self) -> None:
        from graph_hygiene.safety import HARD_SAFETY_STOPS

        # 1. Design Mill target_parent (#10389) wearing any hard safety stop
        for stop_label in sorted(HARD_SAFETY_STOPS):
            snap = GraphSnapshot.load_fixture(FIXTURE_PATH)
            snap.issues[10389].labels.append(stop_label)
            dm_acts = plan_p3_1_design_mill(snap, self.manifest, now_utc=self.now)
            self.assertEqual(len(dm_acts), 1)
            self.assertFalse(dm_acts[0].safety.allowed)  # type: ignore[union-attr]
            self.assertIn(stop_label, dm_acts[0].safety.stop_labels)  # type: ignore[union-attr]

        # 2. Design Mill open old_parent (#8986) wearing any hard safety stop
        for stop_label in sorted(HARD_SAFETY_STOPS):
            snap = GraphSnapshot.load_fixture(FIXTURE_PATH)
            snap.issues[8986] = IssueNode(
                id="I_8986",
                number=8986,
                title="Old open parent",
                state="OPEN",
                updated_at="2026-11-29T12:00:00Z",
                labels=[stop_label],
            )
            dm_acts = plan_p3_1_design_mill(snap, self.manifest, now_utc=self.now)
            self.assertEqual(len(dm_acts), 1)
            self.assertFalse(dm_acts[0].safety.allowed)  # type: ignore[union-attr]
            self.assertIn(stop_label, dm_acts[0].safety.stop_labels)  # type: ignore[union-attr]

        # 3. Closed-parents reparenting target_parent (#10389) wearing any hard safety stop
        custom_manifest = {"p3_1": {"reparent_targets": {"9136": 10389}}}
        for stop_label in sorted(HARD_SAFETY_STOPS):
            snap = GraphSnapshot.load_fixture(FIXTURE_PATH)
            snap.issues[10389].labels.append(stop_label)
            cp_acts = plan_p3_1_closed_parents(snap, custom_manifest, now_utc=self.now)
            r10155 = next(a for a in cp_acts if a.issue_number == 10155)
            self.assertFalse(r10155.safety.allowed)  # type: ignore[union-attr]
            self.assertIn(stop_label, r10155.safety.stop_labels)  # type: ignore[union-attr]

    def test_p3_1_1184_excludes_protected_closed_children(self) -> None:
        # Oracle: README guarantees 3+4 / safety.HARD_SAFETY_STOPS + REVIEW_GUARD_LABELS —
        # PROPERTY: no plan ever contains an executable action whose target carries a
        # protected label. Regression test for the #1184 defect: the planner used to
        # evaluate safety ONLY on the parent and plan detachment of every CLOSED child,
        # including protected ones (#1144/#1156/#1181 user/escalated, #1257/#3316 user/review).
        from graph_hygiene.safety import HARD_SAFETY_STOPS, REVIEW_GUARD_LABELS

        protected_labels = sorted(HARD_SAFETY_STOPS | REVIEW_GUARD_LABELS)
        for label in protected_labels:
            snap = GraphSnapshot.load_fixture(FIXTURE_PATH)
            parent = snap.issues[1184]
            parent.sub_issues = [
                IssueRef(
                    id=r.id,
                    number=r.number,
                    state=r.state,
                    title=r.title,
                    labels=[label],
                )
                if r.number == 2001
                else r
                for r in parent.sub_issues
            ]
            acts = plan_p3_1_1184_cap(snap, self.manifest, now_utc=self.now)
            detached = {
                a.params["sub_issue"]
                for a in acts
                if a.action_type == "remove_sub_issue"
            }
            self.assertNotIn(
                2001,
                detached,
                f"protected child #2001 ({label}) must never be planned for detachment",
            )
            self.assertIn(2002, detached)
            exclusions = [
                a
                for a in acts
                if a.action_type == "audit_only"
                and a.params.get("excluded_from_plan")
                and a.params.get("sub_issue") == 2001
            ]
            self.assertEqual(len(exclusions), 1)
            self.assertFalse(exclusions[0].mutates)
            self.assertIn(label, exclusions[0].params["exclusion_stop_labels"])

        # Both children protected -> zero detachments, two recorded exclusions.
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
            if r.is_closed
            else r
            for r in parent.sub_issues
        ]
        acts = plan_p3_1_1184_cap(snap, self.manifest, now_utc=self.now)
        self.assertEqual([a for a in acts if a.action_type == "remove_sub_issue"], [])
        self.assertEqual(
            len([a for a in acts if a.params.get("excluded_from_plan")]), 2
        )

    def test_p1_2_excludes_protected_closed_blockers(self) -> None:
        # Oracle: same property as the #1184 test, applied to P1.2 edge pruning —
        # the CLOSED blocker's own labels decide, not only the blocked issue's.
        from graph_hygiene.safety import HARD_SAFETY_STOPS, REVIEW_GUARD_LABELS

        protected_labels = sorted(HARD_SAFETY_STOPS | REVIEW_GUARD_LABELS)
        for label in protected_labels:
            snap = GraphSnapshot.load_fixture(FIXTURE_PATH)
            issue = snap.issues[6284]
            issue.blocked_by = [
                IssueRef(
                    id=r.id,
                    number=r.number,
                    state=r.state,
                    closed_at=r.closed_at,
                    labels=[label],
                )
                if r.number == 10695
                else r
                for r in issue.blocked_by
            ]
            acts = plan_p1_2(snap, now_utc=self.now)
            pruned = {
                (a.params["blocked_issue"], a.params["blocking_issue"])
                for a in acts
                if a.action_type == "remove_blocked_by"
            }
            self.assertNotIn(
                (6284, 10695),
                pruned,
                f"protected blocker #10695 ({label}) must never be planned for pruning",
            )
            # An unprotected pair is unaffected.
            self.assertIn((10155, 9084), pruned)
            exclusions = [
                a
                for a in acts
                if a.action_type == "audit_only"
                and a.params.get("excluded_from_plan")
                and a.params.get("blocking_issue") == 10695
            ]
            self.assertEqual(len(exclusions), 1)
            self.assertIn(label, exclusions[0].params["exclusion_stop_labels"])

    def test_p3_1_reparent_evaluates_closed_parent_ref_labels(self) -> None:
        # Oracle: same property — replaceParent=True detaches the child from its old
        # parent, so the old parent's labels (on its IssueRef) are part of the safety
        # decision for BOTH the closed-parents reparent and the Design Mill reparent.
        from graph_hygiene.safety import HARD_SAFETY_STOPS

        custom_manifest = {"p3_1": {"reparent_targets": {"9136": 10389}}}
        for stop_label in sorted(HARD_SAFETY_STOPS):
            snap = GraphSnapshot.load_fixture(FIXTURE_PATH)
            child = snap.issues[10155]
            assert child.parent is not None
            child.parent = IssueRef(
                id=child.parent.id,
                number=child.parent.number,
                state=child.parent.state,
                title=child.parent.title,
                labels=[stop_label],
            )
            cp_acts = plan_p3_1_closed_parents(snap, custom_manifest, now_utc=self.now)
            r10155 = next(a for a in cp_acts if a.issue_number == 10155)
            self.assertEqual(r10155.action_type, "add_sub_issue")
            self.assertFalse(r10155.safety.allowed)  # type: ignore[union-attr]
            self.assertIn(stop_label, r10155.safety.stop_labels)  # type: ignore[union-attr]

        for stop_label in sorted(HARD_SAFETY_STOPS):
            snap = GraphSnapshot.load_fixture(FIXTURE_PATH)
            child = snap.issues[10390]
            assert child.parent is not None
            child.parent = IssueRef(
                id=child.parent.id,
                number=child.parent.number,
                state=child.parent.state,
                title=child.parent.title,
                labels=[stop_label],
            )
            dm_acts = plan_p3_1_design_mill(snap, self.manifest, now_utc=self.now)
            self.assertEqual(len(dm_acts), 1)
            self.assertFalse(dm_acts[0].safety.allowed)  # type: ignore[union-attr]
            self.assertIn(stop_label, dm_acts[0].safety.stop_labels)  # type: ignore[union-attr]

    def test_live_census_baseline_manifest_consistency(self) -> None:
        baseline = self.manifest["live_census_baseline"]
        self.assertEqual(baseline["post_pr"], 18154)
        self.assertEqual(baseline["open_issues"], 713)
        self.assertEqual(baseline["tarjan_scc_cycles"], 0)
        self.assertEqual(baseline["open_closed_parents"], 0)
        self.assertEqual(baseline["issue_1184_sub_issues_total"], 100)
        self.assertEqual(baseline["issue_1184_sub_issues_closed"], 95)
        self.assertEqual(baseline["issue_1184_blocks_issue"], 9060)
        self.assertEqual(
            baseline["remaining_class_b_mutations"],
            sum(baseline["remaining_class_b_breakdown"].values()),
        )
        self.assertEqual(
            baseline["safety_stop_issues_total"],
            sum(baseline["safety_stop_breakdown"].values()),
        )
        self.assertEqual(baseline["class_c_audit_only_entries"], 91)


if __name__ == "__main__":
    unittest.main()
