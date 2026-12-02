"""Playbook P3.1 hierarchy hygiene and P3.2 label taxonomy planners.

- P3.1:
  - #1184 100-cap cleanup: detaches ONLY CLOSED sub-issues (never OPEN sub-issues!) to unblock #9060.
    Each child's OWN labels are evaluated before it is planned for detachment; a protected
    child (hard safety-stop or `user/review`) is excluded from the plan with the exclusion
    recorded as an audit record.
  - Closed-parent audit/reparenting (Appendix F): detects open children of CLOSED parents and
    plans `addSubIssue(..., replaceParent=True)` when an active open target parent is configured,
    or emits structured triage audit records otherwise.
  - Design Mill #10389-#10405 unification: reparents #10390, #10392, #10393 onto #10389.
- P3.2:
  - Legacy colon/underscore status normalization (`status:in-review` -> `status/in-review`,
    `status:to-do` -> `status/triaged`, `status:blocked` -> `status/blocked`,
    `status:done` -> `status/done`, `status/in_progress` -> `status/in-progress`) without
    ever creating a multi-status collision.
  - Multi-status collision reconciler keeping the highest-truth lifecycle status.
  - `queue/*` vs `status/*` contradiction detector: NEVER mutates `queue/*`! Updates `status/*`
    only when unambiguous against native blockers and emits `monitor_reconcile_needed` for stale `queue/*`.
  - Stale draft PR triage audit (#14826, #13371).
"""

from __future__ import annotations

from datetime import datetime
from typing import Any

from .models import GraphSnapshot, IssueNode, PlannedAction
from .safety import (
    BLOCKED_EQUIVALENT_LABELS,
    LEGACY_STATUS_NORMALIZATION_MAP,
    combine_safety_decisions,
    evaluate_issue_safety,
    evaluate_ref_safety,
)

# Lifecycle precedence for reconciling multi-status collisions when native blockers are clear.
STATUS_PRECEDENCE: tuple[str, ...] = (
    "status/done",
    "status/duplicate",
    "status/wontfix",
    "status/superseded",
    "status/ready-to-merge",
    "status/in-review",
    "status/needs-review",
    "status/awaiting-ci",
    "status/in-progress",
    "status/claimed",
    "status/blocked",
    "status/waiting-dependency",
    "status/parked",
    "status/deferred",
    "status/ready",
    "status/queued",
    "status/triaged",
    "status/needs-info",
    "status/needs-triage",
    "status/idea-tracked",
)
_PRECEDENCE_RANK: dict[str, int] = {
    lbl: idx for idx, lbl in enumerate(STATUS_PRECEDENCE)
}

# Queue labels that conflict with specific status/* labels
_QUEUE_BLOCKED_CONFLICTS = frozenset(
    {
        "status/ready",
        "status/queued",
        "status/triaged",
        "status/in-progress",
        "status/claimed",
    }
)
_QUEUE_ACTIVE_LABELS = frozenset({"queue/queued", "queue/claimed", "queue/in-progress"})
_QUEUE_ACTIVE_CONFLICTS = frozenset(
    {"status/blocked", "status/waiting-dependency", "status/parked", "status/deferred"}
)
_QUEUE_PARKED_CONFLICTS = frozenset(
    {"status/in-progress", "status/claimed", "status/ready", "status/queued"}
)


def _select_canonical_winner(issue: IssueNode, canonical_statuses: list[str]) -> str:
    """Pick the single highest-truth canonical status/* label for an issue."""
    if issue.open_blockers:
        if "status/blocked" in canonical_statuses:
            return "status/blocked"
        if "status/waiting-dependency" in canonical_statuses:
            return "status/waiting-dependency"
    return min(
        canonical_statuses, key=lambda lbl: (_PRECEDENCE_RANK.get(lbl, 999), lbl)
    )


def plan_p3_1_1184_cap(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
) -> list[PlannedAction]:
    """Detach CLOSED sub-issues from #1184 (NEVER detaching OPEN sub-issues) to unblock #9060.

    Safety is evaluated PER CHILD on the child's own labels (carried on its
    `IssueRef`, plus its full `IssueNode` when the snapshot has one): a CLOSED
    child carrying a hard safety-stop label (`held`, `user/owned`, `do-not-merge`,
    `do-not-auto-edit`, `user/escalated`) or the `user/review` guard is NEVER
    detached — it is excluded from the plan and the exclusion is recorded as an
    `audit_only` plan record naming the protecting labels.
    """
    p3_1 = manifest.get("p3_1") or {}
    cap_num = int(p3_1.get("sub_issue_cap_issue", 1184))
    unblocks_num = int(p3_1.get("sub_issue_cap_unblocks", 9060))
    parent = snapshot.get_issue(cap_num)
    if parent is None or not parent.is_open:
        return []

    closed_children = sorted(parent.closed_sub_issues, key=lambda ref: ref.number)
    if not closed_children:
        return [
            PlannedAction(
                playbook_id="P3.1",
                action_type="audit_only",
                issue_number=cap_num,
                issue_id=parent.id,
                summary=(
                    f"P3.1: #{cap_num} has 0 CLOSED sub-issues remaining "
                    f"({len(parent.open_sub_issues)} OPEN sub-issues preserved)"
                ),
                params={
                    "open_sub_issues": [c.number for c in parent.open_sub_issues],
                    "unblocks": unblocks_num,
                },
                mutates=False,
                phase=50,
            )
        ]

    parent_safety = evaluate_issue_safety(
        parent,
        "remove_sub_issue",
        now_utc=now_utc,
        cooldown_minutes=cooldown_minutes,
    )
    actions: list[PlannedAction] = []
    for child in closed_children:
        child_safety = evaluate_ref_safety(child, "remove_sub_issue")
        child_node = snapshot.get_issue(child.number)
        if child_node is not None:
            child_safety = combine_safety_decisions(
                child_safety,
                evaluate_issue_safety(
                    child_node,
                    "remove_sub_issue",
                    now_utc=now_utc,
                    cooldown_minutes=cooldown_minutes,
                ),
            )
        if not child_safety.allowed:
            actions.append(
                PlannedAction(
                    playbook_id="P3.1",
                    action_type="audit_only",
                    issue_number=cap_num,
                    issue_id=parent.id,
                    summary=(
                        f"P3.1: EXCLUDED CLOSED sub-issue #{child.number} from #{cap_num} "
                        f"detachment — protected by {child_safety.stop_labels} "
                        f"({child_safety.reason}); protected endpoints are never detached"
                    ),
                    params={
                        "parent_issue": cap_num,
                        "parent_issue_id": parent.id,
                        "sub_issue": child.number,
                        "sub_issue_id": child.id,
                        "sub_issue_state": child.state,
                        "excluded_from_plan": True,
                        "exclusion_reason": child_safety.reason,
                        "exclusion_violated_rules": child_safety.violated_rules,
                        "exclusion_stop_labels": child_safety.stop_labels,
                        "unblocks": unblocks_num,
                    },
                    mutates=False,
                    phase=50,
                )
            )
            continue
        actions.append(
            PlannedAction(
                playbook_id="P3.1",
                action_type="remove_sub_issue",
                issue_number=cap_num,
                issue_id=parent.id,
                summary=(
                    f"P3.1: detach CLOSED sub-issue #{child.number} from #{cap_num} "
                    f"(frees 100-cap slot for #{unblocks_num}; OPEN sub-issues preserved)"
                ),
                params={
                    "parent_issue": cap_num,
                    "parent_issue_id": parent.id,
                    "sub_issue": child.number,
                    "sub_issue_id": child.id,
                    "sub_issue_state": child.state,
                    "unblocks": unblocks_num,
                },
                mutates=True,
                safety=combine_safety_decisions(parent_safety, child_safety),
                phase=40,
            )
        )
    return actions


def plan_p3_1_closed_parents(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
) -> list[PlannedAction]:
    """Detect all open issues whose native parent is CLOSED; reparent if target configured, else audit."""
    p3_1 = manifest.get("p3_1") or {}
    reparent_targets: dict[int, int] = {
        int(k): int(v) for k, v in (p3_1.get("reparent_targets") or {}).items()
    }
    actions: list[PlannedAction] = []

    for issue in snapshot.open_issues():
        if issue.parent is None or not issue.parent.is_closed:
            continue
        closed_parent_num = issue.parent.number
        target_parent_num = reparent_targets.get(closed_parent_num)
        target_parent = (
            snapshot.get_issue(target_parent_num)
            if target_parent_num is not None
            else None
        )

        if target_parent is not None and target_parent.is_open:
            # replaceParent=True also detaches the child from its CLOSED parent, so
            # the closed parent's own labels (on its IssueRef) are evaluated too.
            safety_decisions = [
                evaluate_issue_safety(
                    issue,
                    "add_sub_issue",
                    now_utc=now_utc,
                    cooldown_minutes=cooldown_minutes,
                ),
                evaluate_issue_safety(
                    target_parent,
                    "add_sub_issue",
                    now_utc=now_utc,
                    cooldown_minutes=cooldown_minutes,
                ),
            ]
            if issue.parent is not None:
                safety_decisions.append(
                    evaluate_ref_safety(issue.parent, "add_sub_issue")
                )
            safety = combine_safety_decisions(*safety_decisions)
            actions.append(
                PlannedAction(
                    playbook_id="P3.1",
                    action_type="add_sub_issue",
                    issue_number=issue.number,
                    issue_id=issue.id,
                    summary=(
                        f"P3.1: reparent open #{issue.number} from CLOSED parent #{closed_parent_num} "
                        f"-> OPEN parent #{target_parent.number} (replaceParent=True)"
                    ),
                    params={
                        "parent_issue": target_parent.number,
                        "parent_issue_id": target_parent.id,
                        "sub_issue": issue.number,
                        "sub_issue_id": issue.id,
                        "previous_closed_parent": closed_parent_num,
                        "replace_parent": True,
                    },
                    mutates=True,
                    safety=safety,
                    phase=40,
                )
            )
        else:
            actions.append(
                PlannedAction(
                    playbook_id="P3.1",
                    action_type="audit_only",
                    issue_number=issue.number,
                    issue_id=issue.id,
                    summary=(
                        f"P3.1 (Appendix F): open #{issue.number} has CLOSED native parent "
                        f"#{closed_parent_num} — needs target open parent selection"
                    ),
                    params={
                        "closed_parent": closed_parent_num,
                        "closed_parent_title": issue.parent.title,
                    },
                    mutates=False,
                    phase=50,
                )
            )
    return actions


def plan_p3_1_design_mill(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
) -> list[PlannedAction]:
    """Unify Design Mill (#10390, #10392, #10393) under #10389 via atomic replaceParent=True."""
    dm = (manifest.get("p3_1") or {}).get("design_mill") or {}
    target_parent_num = int(dm.get("target_parent", 10389))
    target_parent = snapshot.get_issue(target_parent_num)
    if target_parent is None or not target_parent.is_open:
        return []

    actions: list[PlannedAction] = []
    for child_num in (
        int(n) for n in (dm.get("children_to_reparent") or [10390, 10392, 10393])
    ):
        child = snapshot.get_issue(child_num)
        if child is None or not child.is_open:
            continue
        if child.parent is not None and child.parent.number == target_parent_num:
            continue
        prev_parent = child.parent.number if child.parent else None
        safety_decisions = [
            evaluate_issue_safety(
                child,
                "add_sub_issue",
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
            ),
            evaluate_issue_safety(
                target_parent,
                "add_sub_issue",
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
            ),
        ]
        old_parent = (
            snapshot.get_issue(prev_parent) if prev_parent is not None else None
        )
        if old_parent is not None and old_parent.is_open:
            safety_decisions.append(
                evaluate_issue_safety(
                    old_parent,
                    "add_sub_issue",
                    now_utc=now_utc,
                    cooldown_minutes=cooldown_minutes,
                )
            )
        elif child.parent is not None:
            # Old parent is CLOSED or absent as a full node: evaluate the labels
            # carried on the child's parent IssueRef so a protected old parent
            # still blocks the detachment half of the reparent.
            safety_decisions.append(evaluate_ref_safety(child.parent, "add_sub_issue"))
        safety = combine_safety_decisions(*safety_decisions)
        actions.append(
            PlannedAction(
                playbook_id="P3.1",
                action_type="add_sub_issue",
                issue_number=child.number,
                issue_id=child.id,
                summary=(
                    f"P3.1 (Design Mill): reparent #{child.number} from #{prev_parent} "
                    f"-> #{target_parent_num} (replaceParent=True)"
                ),
                params={
                    "parent_issue": target_parent_num,
                    "parent_issue_id": target_parent.id,
                    "sub_issue": child.number,
                    "sub_issue_id": child.id,
                    "previous_parent": prev_parent,
                    "replace_parent": True,
                },
                mutates=True,
                safety=safety,
                phase=40,
            )
        )
    return actions


def plan_p3_2_legacy_labels(
    snapshot: GraphSnapshot,
    now_utc: datetime,
    cooldown_minutes: int = 15,
) -> list[PlannedAction]:
    """Normalize legacy `status:*` colon & `status/in_progress` labels without creating collisions."""
    known_labels = set(snapshot.labels_by_name) or None
    actions: list[PlannedAction] = []

    for issue in snapshot.open_issues():
        legacy_present = sorted(
            lbl for lbl in issue.labels if lbl in LEGACY_STATUS_NORMALIZATION_MAP
        )
        if not legacy_present:
            continue

        existing_canonical = {
            lbl for lbl in issue.status_labels if lbl != "status/in_progress"
        }

        add_labels: list[str] = []
        if not existing_canonical:
            # Map highest-precedence canonical target among legacy labels present
            mapped = sorted(
                {LEGACY_STATUS_NORMALIZATION_MAP[lbl] for lbl in legacy_present}
            )
            chosen = _select_canonical_winner(issue, mapped)
            add_labels = [chosen]

        action_type = "replace_labels" if add_labels else "remove_labels"
        safety = evaluate_issue_safety(
            issue,
            action_type,
            now_utc=now_utc,
            cooldown_minutes=cooldown_minutes,
            add_labels=add_labels,
            remove_labels=legacy_present,
            known_repo_labels=known_labels,
        )
        summary = (
            f"P3.2: normalize legacy {legacy_present} -> {add_labels} on #{issue.number}"
            if add_labels
            else f"P3.2: remove redundant legacy {legacy_present} on #{issue.number} "
            f"(canonical {sorted(existing_canonical)} already present)"
        )
        actions.append(
            PlannedAction(
                playbook_id="P3.2",
                action_type=action_type,
                issue_number=issue.number,
                issue_id=issue.id,
                summary=summary,
                params={
                    "remove_labels": legacy_present,
                    "add_labels": add_labels,
                    "existing_canonical_status": sorted(existing_canonical),
                },
                mutates=True,
                safety=safety,
                phase=30,
            )
        )

    return actions


def plan_p3_2_multi_status_collisions(
    snapshot: GraphSnapshot,
    now_utc: datetime,
    cooldown_minutes: int = 15,
) -> list[PlannedAction]:
    """Detect and reconcile open issues carrying >=2 canonical `status/*` labels."""
    known_labels = set(snapshot.labels_by_name) or None
    actions: list[PlannedAction] = []

    for issue in snapshot.open_issues():
        canonical = sorted(
            lbl for lbl in issue.status_labels if lbl != "status/in_progress"
        )
        if len(canonical) < 2:
            continue
        winner = _select_canonical_winner(issue, canonical)
        redundant = [lbl for lbl in canonical if lbl != winner]
        safety = evaluate_issue_safety(
            issue,
            "remove_labels",
            now_utc=now_utc,
            cooldown_minutes=cooldown_minutes,
            remove_labels=redundant,
            known_repo_labels=known_labels,
        )
        actions.append(
            PlannedAction(
                playbook_id="P3.2",
                action_type="remove_labels",
                issue_number=issue.number,
                issue_id=issue.id,
                summary=(
                    f"P3.2: reconcile multi-status collision on #{issue.number} — "
                    f"keep {winner}, remove {redundant}"
                ),
                params={
                    "keep_label": winner,
                    "remove_labels": redundant,
                    "open_blockers": [b.number for b in issue.open_blockers],
                },
                mutates=True,
                safety=safety,
                phase=35,
            )
        )
    return actions


def plan_p3_2_queue_contradictions(
    snapshot: GraphSnapshot,
    now_utc: datetime,
    cooldown_minutes: int = 15,
) -> list[PlannedAction]:
    """Detect `queue/*` vs `status/*` contradictions WITHOUT EVER mutating `queue/*`."""
    known_labels = set(snapshot.labels_by_name) or None
    actions: list[PlannedAction] = []

    for issue in snapshot.open_issues():
        q_labels = set(issue.queue_labels)
        s_labels = set(issue.status_labels)
        if not q_labels or not s_labels:
            continue

        contradiction: str | None = None
        if "queue/blocked" in q_labels and (s_labels & _QUEUE_BLOCKED_CONFLICTS):
            contradiction = (
                f"queue/blocked vs {sorted(s_labels & _QUEUE_BLOCKED_CONFLICTS)}"
            )
        elif (q_labels & _QUEUE_ACTIVE_LABELS) and (s_labels & _QUEUE_ACTIVE_CONFLICTS):
            contradiction = (
                f"{sorted(q_labels & _QUEUE_ACTIVE_LABELS)} vs "
                f"{sorted(s_labels & _QUEUE_ACTIVE_CONFLICTS)}"
            )
        elif "queue/parked" in q_labels and (s_labels & _QUEUE_PARKED_CONFLICTS):
            contradiction = (
                f"queue/parked vs {sorted(s_labels & _QUEUE_PARKED_CONFLICTS)}"
            )

        if contradiction is None:
            continue

        has_open_blockers = len(issue.open_blockers) > 0

        # If native graph truth proves issue IS open-blocked yet status/* says ready/queued/triaged:
        if has_open_blockers and not (s_labels & BLOCKED_EQUIVALENT_LABELS):
            wrong_statuses = sorted(s_labels & _QUEUE_BLOCKED_CONFLICTS)
            if wrong_statuses and "status/in-progress" not in wrong_statuses:
                safety = evaluate_issue_safety(
                    issue,
                    "replace_labels",
                    now_utc=now_utc,
                    cooldown_minutes=cooldown_minutes,
                    add_labels=["status/blocked"],
                    remove_labels=wrong_statuses,
                    known_repo_labels=known_labels,
                )
                actions.append(
                    PlannedAction(
                        playbook_id="P3.2",
                        action_type="replace_labels",
                        issue_number=issue.number,
                        issue_id=issue.id,
                        summary=(
                            f"P3.2: align status/* on #{issue.number} ({wrong_statuses} -> "
                            f"status/blocked) to match live open blockers (queue/* untouched)"
                        ),
                        params={
                            "contradiction": contradiction,
                            "add_labels": ["status/blocked"],
                            "remove_labels": wrong_statuses,
                            "queue_labels_untouched": sorted(q_labels),
                        },
                        mutates=True,
                        safety=safety,
                        phase=35,
                    )
                )

        # Always emit monitor_reconcile_needed when queue/* itself disagrees with live DAG truth
        queue_stale = (
            ("queue/blocked" in q_labels and not has_open_blockers)
            or (bool(q_labels & _QUEUE_ACTIVE_LABELS) and has_open_blockers)
            or ("queue/parked" in q_labels)
        )
        if queue_stale or not has_open_blockers:
            actions.append(
                PlannedAction(
                    playbook_id="P3.2",
                    action_type="monitor_reconcile_needed",
                    issue_number=issue.number,
                    issue_id=issue.id,
                    summary=(
                        f"P3.2: queue/* vs status/* contradiction on #{issue.number} "
                        f"({contradiction}; open_blockers={len(issue.open_blockers)}) — "
                        "NEVER mutate queue/*; fleet monitor reconciliation required"
                    ),
                    params={
                        "contradiction": contradiction,
                        "queue_labels": sorted(q_labels),
                        "status_labels": sorted(s_labels),
                        "open_blockers": [b.number for b in issue.open_blockers],
                    },
                    mutates=False,
                    phase=50,
                )
            )

    return actions


def plan_p3_2_stale_draft_prs(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
) -> list[PlannedAction]:
    """Emit comment-only triage audit records for stale draft PRs (#14826, #13371)."""
    p3_2 = manifest.get("p3_2") or {}
    actions: list[PlannedAction] = []
    for entry in p3_2.get("stale_draft_prs") or []:
        pr_num = int(entry["pr"])
        pr_obj = snapshot.pull_requests.get(pr_num)
        state = (
            pr_obj.get("state", "NOT_IN_OPEN_SNAPSHOT")
            if pr_obj
            else "NOT_IN_OPEN_SNAPSHOT"
        )
        actions.append(
            PlannedAction(
                playbook_id="P3.2",
                action_type="audit_only",
                issue_number=pr_num,
                issue_id=str(pr_obj.get("id", "")) if pr_obj else "",
                summary=(
                    f"P3.2: stale draft PR #{pr_num} (state={state}; "
                    f"targets closed #{entry.get('target_closed_issue')}): "
                    f"{entry.get('reason', '')} — comment-only triage audit"
                ),
                params={
                    "pr": pr_num,
                    "state": state,
                    "target_closed_issue": entry.get("target_closed_issue"),
                    "reason": entry.get("reason", ""),
                },
                mutates=False,
                phase=50,
            )
        )
    return actions


def plan_p3_hierarchy(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
    include_1184: bool = True,
    include_closed_parents: bool = True,
    include_design_mill: bool = True,
    include_legacy_labels: bool = True,
    include_multi_status: bool = True,
    include_queue_contradictions: bool = True,
    include_draft_prs: bool = True,
) -> list[PlannedAction]:
    """Run all selected P3.1 hierarchy and P3.2 label taxonomy planners."""
    actions: list[PlannedAction] = []
    if include_1184:
        actions.extend(
            plan_p3_1_1184_cap(snapshot, manifest, now_utc, cooldown_minutes)
        )
    if include_closed_parents:
        actions.extend(
            plan_p3_1_closed_parents(snapshot, manifest, now_utc, cooldown_minutes)
        )
    if include_design_mill:
        actions.extend(
            plan_p3_1_design_mill(snapshot, manifest, now_utc, cooldown_minutes)
        )
    if include_legacy_labels:
        actions.extend(plan_p3_2_legacy_labels(snapshot, now_utc, cooldown_minutes))
    if include_multi_status:
        actions.extend(
            plan_p3_2_multi_status_collisions(snapshot, now_utc, cooldown_minutes)
        )
    if include_queue_contradictions:
        actions.extend(
            plan_p3_2_queue_contradictions(snapshot, now_utc, cooldown_minutes)
        )
    if include_draft_prs:
        actions.extend(plan_p3_2_stale_draft_prs(snapshot, manifest))
    return actions
