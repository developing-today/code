"""Playbook P0.2, P0.5, and P0.6 blocker & status-hygiene planners.

- P0.2: #14866 Workers + D1 emergency cutover blocker alignment (#14942-#14952, #14084, #14968, #14107, #14863)
- P0.5: Dynamic silently-unblocked (D2) + D5-(c) stale blocked issues (guards #14403 prose rollout gate; NEVER mutates queue/*)
- P0.6: Dynamic status/in-progress issues with OPEN native blockers (special-cases umbrella #1400)
"""

from __future__ import annotations

from datetime import datetime
from typing import Any

from .manifests import class_c_protected_issue_numbers, load_class_c_ledger
from .models import GraphSnapshot, PlannedAction
from .safety import BLOCKED_EQUIVALENT_LABELS, evaluate_issue_safety


def plan_p0_2(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
) -> list[PlannedAction]:
    """Plan P0.2 (#14866 emergency cutover) label & blocker hygiene actions."""
    p0_2 = manifest.get("p0_2") or {}
    actions: list[PlannedAction] = []
    known_labels = set(snapshot.labels_by_name) or None

    candidate_nums = sorted(
        {
            int(p0_2.get("umbrella_issue", 14866)),
            *(int(n) for n in (p0_2.get("slice_issues") or [])),
            *(int(n) for n in (p0_2.get("related_issues") or [])),
        }
    )

    for num in candidate_nums:
        issue = snapshot.get_issue(num)
        if issue is None or not issue.is_open:
            continue
        open_blockers = issue.open_blockers
        if not open_blockers:
            continue

        blocker_refs = ", ".join(f"#{b.number}" for b in open_blockers)
        labels = issue.label_set

        if "status/in-progress" in labels:
            remove_lbls = ["status/in-progress"]
            add_lbls = (
                [] if (labels & BLOCKED_EQUIVALENT_LABELS) else ["status/blocked"]
            )
            action_type = "replace_labels" if add_lbls else "remove_labels"
            safety = evaluate_issue_safety(
                issue,
                action_type,
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
                add_labels=add_lbls,
                remove_labels=remove_lbls,
                known_repo_labels=known_labels,
            )
            actions.append(
                PlannedAction(
                    playbook_id="P0.2",
                    action_type=action_type,
                    issue_number=issue.number,
                    issue_id=issue.id,
                    summary=(
                        f"P0.2: flip status/in-progress -> status/blocked on #{issue.number} "
                        f"(open blockers: {blocker_refs})"
                    ),
                    params={
                        "add_labels": add_lbls,
                        "remove_labels": remove_lbls,
                        "open_blockers": [b.number for b in open_blockers],
                    },
                    mutates=True,
                    safety=safety,
                    phase=30,
                )
            )
        elif not (labels & BLOCKED_EQUIVALENT_LABELS):
            remove_lbls = (
                ["status/needs-triage"] if "status/needs-triage" in labels else []
            )
            add_lbls = ["status/blocked"]
            action_type = "replace_labels" if remove_lbls else "add_labels"
            safety = evaluate_issue_safety(
                issue,
                action_type,
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
                add_labels=add_lbls,
                remove_labels=remove_lbls,
                known_repo_labels=known_labels,
            )
            actions.append(
                PlannedAction(
                    playbook_id="P0.2",
                    action_type=action_type,
                    issue_number=issue.number,
                    issue_id=issue.id,
                    summary=(
                        f"P0.2: add status/blocked on #{issue.number} "
                        f"(open blockers: {blocker_refs})"
                    ),
                    params={
                        "add_labels": add_lbls,
                        "remove_labels": remove_lbls,
                        "open_blockers": [b.number for b in open_blockers],
                    },
                    mutates=True,
                    safety=safety,
                    phase=30,
                )
            )

    # Audit missing P0.2 prose edges (wired via P1.3 with Tarjan SCC gate)
    for edge in p0_2.get("prose_edges") or []:
        blocked_num = int(edge["blocked"])
        blocker_num = int(edge["blocker"])
        blocked_issue = snapshot.get_issue(blocked_num)
        blocker_issue = snapshot.get_issue(blocker_num)
        if blocked_issue is None or blocker_issue is None:
            continue
        if not blocked_issue.is_open or not blocker_issue.is_open:
            continue
        existing = {b.number for b in blocked_issue.blocked_by}
        if blocker_num not in existing:
            actions.append(
                PlannedAction(
                    playbook_id="P0.2",
                    action_type="audit_only",
                    issue_number=blocked_num,
                    issue_id=blocked_issue.id,
                    summary=(
                        f"P0.2->P1.3: missing native edge #{blocked_num} blockedBy #{blocker_num} "
                        f"({edge.get('context', '')}); wire via `p1-edges --wire-prose`"
                    ),
                    params={
                        "blocked": blocked_num,
                        "blocker": blocker_num,
                        "delegate_to": "P1.3",
                    },
                    mutates=False,
                    phase=50,
                )
            )

    return actions


def plan_p0_5(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
    class_c_ledger: dict[str, Any] | None = None,
) -> list[PlannedAction]:
    """Plan P0.5 silently-unblocked (D2) + D5-(c) stale blocked label removals.

    Guarantees:
    - Guards #14403 (and any configured prose rollout gate hold) when prose blockers
      are still open in the live snapshot.
    - Guards all Class [C] protected issues (D5-a hardware/human gates, shipped tracking homes,
      and external boundaries) so they never lose `status/blocked`.
    - NEVER adds or removes `queue/blocked` (emits `monitor_reconcile_needed` instead).
    """
    p0_5 = manifest.get("p0_5") or {}
    rollout_holds: dict[int, dict[str, Any]] = {
        int(k): v for k, v in (p0_5.get("prose_rollout_gate_holds") or {}).items()
    }
    d5_c_map: dict[int, str] = {
        int(item["issue"]): str(item.get("reason", ""))
        for item in (p0_5.get("d5_c_stale_blocked") or [])
    }
    ledger = class_c_ledger if class_c_ledger is not None else load_class_c_ledger()
    class_c_protected = class_c_protected_issue_numbers(ledger)

    known_labels = set(snapshot.labels_by_name) or None
    actions: list[PlannedAction] = []
    handled: set[int] = set()

    for issue in snapshot.open_issues():
        has_blocked_status = bool(issue.label_set & BLOCKED_EQUIVALENT_LABELS)
        has_queue_blocked = "queue/blocked" in issue.label_set
        is_d2_silently_unblocked = (
            len(issue.open_blockers) == 0
            and len(issue.closed_blockers) >= 1
            and (has_blocked_status or has_queue_blocked)
        )
        is_d5_c = issue.number in d5_c_map and (has_blocked_status or has_queue_blocked)

        if not (is_d2_silently_unblocked or is_d5_c):
            continue

        # If D5-(c) issue gained an open blocker live, never strip blocked labels.
        if len(issue.open_blockers) > 0:
            actions.append(
                PlannedAction(
                    playbook_id="P0.5",
                    action_type="audit_only",
                    issue_number=issue.number,
                    issue_id=issue.id,
                    summary=(
                        f"P0.5: skip #{issue.number} (live open blockers present: "
                        + ", ".join(f"#{b.number}" for b in issue.open_blockers)
                        + ")"
                    ),
                    params={"open_blockers": [b.number for b in issue.open_blockers]},
                    mutates=False,
                    phase=50,
                )
            )
            handled.add(issue.number)
            continue

        # Prose rollout gate hold (e.g., #14403 gated on #9155 / #13685)
        if issue.number in rollout_holds:
            hold = rollout_holds[issue.number]
            prose_blockers = [int(x) for x in (hold.get("prose_blockers") or [])]
            still_open_prose = [
                n
                for n in prose_blockers
                if (snapshot.get_issue(n) is not None and snapshot.get_issue(n).is_open)  # type: ignore[union-attr]
            ]
            if still_open_prose:
                actions.append(
                    PlannedAction(
                        playbook_id="P0.5",
                        action_type="audit_only",
                        issue_number=issue.number,
                        issue_id=issue.id,
                        summary=(
                            f"P0.5: HOLD removing blocked label on #{issue.number} — open prose "
                            f"rollout gates {['#' + str(n) for n in still_open_prose]} still open; "
                            "prune closed native blocker via P1.2 only"
                        ),
                        params={
                            "hold_reason": hold.get("reason", ""),
                            "open_prose_blockers": still_open_prose,
                            "closed_native_blockers": [
                                b.number for b in issue.closed_blockers
                            ],
                        },
                        mutates=False,
                        phase=50,
                    )
                )
                handled.add(issue.number)
                continue

        # Class [C] hardware/human/external gate protection (D5-a gates must never lose status/blocked)
        if issue.number in class_c_protected:
            actions.append(
                PlannedAction(
                    playbook_id="P0.5",
                    action_type="audit_only",
                    issue_number=issue.number,
                    issue_id=issue.id,
                    summary=(
                        f"P0.5: HOLD removing blocked label on #{issue.number} — "
                        "protected by Class [C] hardware/human/external gate ledger"
                    ),
                    params={
                        "class_c_protected": True,
                        "closed_native_blockers": [
                            b.number for b in issue.closed_blockers
                        ],
                    },
                    mutates=False,
                    phase=50,
                )
            )
            handled.add(issue.number)
            continue

        if has_blocked_status:
            to_remove = sorted(issue.label_set & BLOCKED_EQUIVALENT_LABELS)
            safety = evaluate_issue_safety(
                issue,
                "remove_labels",
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
                remove_labels=to_remove,
                known_repo_labels=known_labels,
            )
            source_tag = (
                "D2 silently-unblocked"
                if is_d2_silently_unblocked
                else f"D5-(c) stale blocked ({d5_c_map.get(issue.number, '')})"
            )
            actions.append(
                PlannedAction(
                    playbook_id="P0.5",
                    action_type="remove_labels",
                    issue_number=issue.number,
                    issue_id=issue.id,
                    summary=(
                        f"P0.5: remove stale {to_remove} on #{issue.number} ({source_tag}; "
                        f"0 open native blockers)"
                    ),
                    params={
                        "remove_labels": to_remove,
                        "closed_blockers": [b.number for b in issue.closed_blockers],
                        "source": "D2" if is_d2_silently_unblocked else "D5-c",
                    },
                    mutates=True,
                    safety=safety,
                    phase=30,
                )
            )

        if has_queue_blocked:
            actions.append(
                PlannedAction(
                    playbook_id="P0.5",
                    action_type="monitor_reconcile_needed",
                    issue_number=issue.number,
                    issue_id=issue.id,
                    summary=(
                        f"P0.5: #{issue.number} carries queue/blocked with 0 open native blockers; "
                        "NEVER mutate queue/* directly — fleet monitor reconciliation required"
                    ),
                    params={
                        "queue_label": "queue/blocked",
                        "open_blockers": [],
                        "closed_blockers": [b.number for b in issue.closed_blockers],
                    },
                    mutates=False,
                    phase=50,
                )
            )
        handled.add(issue.number)

    return actions


def plan_p0_6(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
    already_planned_issues: set[int] | None = None,
) -> list[PlannedAction]:
    """Plan P0.6 fixes for open issues wearing status/in-progress while natively blocked."""
    p0_6 = manifest.get("p0_6") or {}
    umbrella_exceptions = {int(n) for n in (p0_6.get("umbrella_exceptions") or [1400])}
    known_labels = set(snapshot.labels_by_name) or None
    skip_nums = already_planned_issues or set()
    actions: list[PlannedAction] = []

    for issue in snapshot.open_issues():
        if "status/in-progress" not in issue.label_set:
            continue
        open_blockers = issue.open_blockers
        if not open_blockers:
            continue
        if issue.number in skip_nums:
            continue

        blocker_refs = ", ".join(f"#{b.number}" for b in open_blockers)

        if issue.number in umbrella_exceptions:
            actions.append(
                PlannedAction(
                    playbook_id="P0.6",
                    action_type="audit_only",
                    issue_number=issue.number,
                    issue_id=issue.id,
                    summary=(
                        f"P0.6: umbrella exception #{issue.number} wears status/in-progress with "
                        f"open blocker(s) [{blocker_refs}] — emit sub-slice narrowing plan "
                        "instead of blanket-blocking the active umbrella"
                    ),
                    params={
                        "umbrella_exception": True,
                        "open_blockers": [b.number for b in open_blockers],
                        "recommended_action": "narrow blockedBy edge to the specific blocked sub-slice",
                    },
                    mutates=False,
                    phase=50,
                )
            )
            continue

        remove_lbls = ["status/in-progress"]
        add_lbls = (
            [] if (issue.label_set & BLOCKED_EQUIVALENT_LABELS) else ["status/blocked"]
        )
        action_type = "replace_labels" if add_lbls else "remove_labels"
        safety = evaluate_issue_safety(
            issue,
            action_type,
            now_utc=now_utc,
            cooldown_minutes=cooldown_minutes,
            add_labels=add_lbls,
            remove_labels=remove_lbls,
            known_repo_labels=known_labels,
        )
        actions.append(
            PlannedAction(
                playbook_id="P0.6",
                action_type=action_type,
                issue_number=issue.number,
                issue_id=issue.id,
                summary=(
                    f"P0.6: flip status/in-progress -> status/blocked on #{issue.number} "
                    f"(open blockers: {blocker_refs})"
                ),
                params={
                    "add_labels": add_lbls,
                    "remove_labels": remove_lbls,
                    "open_blockers": [b.number for b in open_blockers],
                },
                mutates=True,
                safety=safety,
                phase=30,
            )
        )

    return actions


def plan_p0_blockers(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
    include_p0_2: bool = True,
    include_p0_5: bool = True,
    include_p0_6: bool = True,
    class_c_ledger: dict[str, Any] | None = None,
) -> list[PlannedAction]:
    """Run all selected P0 blocker hygiene planners without duplicate per-issue label flips."""
    actions: list[PlannedAction] = []
    p0_2_mutated_issues: set[int] = set()

    if include_p0_2:
        p0_2_actions = plan_p0_2(snapshot, manifest, now_utc, cooldown_minutes)
        actions.extend(p0_2_actions)
        for act in p0_2_actions:
            if act.mutates:
                p0_2_mutated_issues.add(act.issue_number)

    if include_p0_5:
        actions.extend(
            plan_p0_5(
                snapshot,
                manifest,
                now_utc,
                cooldown_minutes,
                class_c_ledger=class_c_ledger,
            )
        )

    if include_p0_6:
        actions.extend(
            plan_p0_6(
                snapshot,
                manifest,
                now_utc,
                cooldown_minutes,
                already_planned_issues=p0_2_mutated_issues,
            )
        )

    return actions
