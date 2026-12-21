"""Playbook P1.1, P1.2, P1.3, and P1.4 DAG integrity planners.

- P1.1: #6073 <-> #6067/#6068 Lab switch cycle-inversion safe flip (remove inverted edges FIRST,
  require explicit `--confirm-inversion-flip`, pre & post Tarjan SCC 0-cycle verification).
- P1.2: Dynamic pruning of all stale CLOSED `blockedBy` edges on open issues.
- P1.3: Reconcile all 50 cycle-safe Appendix E.1 edges + 4 book gates against live state
  with `#6073` inversion abort guard & Tarjan SCC 0-cycle gate, plus report 7 Appendix E.2
  cross-repo tracking edges.
- P1.4: Dynamic detection of live open-blocked issues missing `status/blocked` / `status/waiting-dependency`.
"""

from __future__ import annotations

from datetime import datetime
from typing import Any

from .models import GraphSnapshot, PlannedAction
from .safety import (
    BLOCKED_EQUIVALENT_LABELS,
    combine_safety_decisions,
    evaluate_issue_safety,
    evaluate_ref_safety,
)
from .tarjan import InversionGuardError, check_lab_inversion_guard, simulate_edge_batch


def plan_p1_1(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
    confirm_inversion_flip: bool = False,
) -> tuple[list[PlannedAction], set[tuple[int, int]], set[tuple[int, int]]]:
    """Plan P1.1 Lab switch inversion safe flip (#6073 <-> #6067/#6068).

    Returns `(actions, planned_removes, planned_adds)`.
    STEP 1 removes (`phase=10`) are always scheduled strictly before STEP 2 adds (`phase=20`).
    """
    p1_1 = manifest.get("p1_1") or {}
    live_edges = snapshot.open_blocked_by_edges()
    open_nodes = [i.number for i in snapshot.open_issues()]

    target_removes = [
        (int(e["blocked"]), int(e["blocker"])) for e in (p1_1.get("remove_edges") or [])
    ]
    target_adds = [
        (int(e["blocked"]), int(e["blocker"])) for e in (p1_1.get("add_edges") or [])
    ]

    needed_removes: list[tuple[int, int]] = []
    for blocked_n, blocker_n in target_removes:
        if (blocked_n, blocker_n) in live_edges:
            needed_removes.append((blocked_n, blocker_n))

    needed_adds: list[tuple[int, int]] = []
    for blocked_n, blocker_n in target_adds:
        b_issue = snapshot.get_issue(blocked_n)
        r_issue = snapshot.get_issue(blocker_n)
        if (
            b_issue is None
            or r_issue is None
            or not b_issue.is_open
            or not r_issue.is_open
        ):
            continue
        if (blocked_n, blocker_n) not in live_edges:
            needed_adds.append((blocked_n, blocker_n))

    if not needed_removes and not needed_adds:
        return (
            [
                PlannedAction(
                    playbook_id="P1.1",
                    action_type="audit_only",
                    issue_number=6073,
                    issue_id=snapshot.get_issue(6073).id
                    if snapshot.get_issue(6073)
                    else "",
                    summary="P1.1: Lab switch DAG already aligned (0 inverted edges, all forward edges present)",
                    params={"already_aligned": True},
                    mutates=False,
                    phase=50,
                )
            ],
            set(),
            set(),
        )

    if not confirm_inversion_flip:
        return (
            [
                PlannedAction(
                    playbook_id="P1.1",
                    action_type="audit_only",
                    issue_number=6073,
                    issue_id=snapshot.get_issue(6073).id
                    if snapshot.get_issue(6073)
                    else "",
                    summary=(
                        "P1.1: Lab switch inversion flip requires explicit --confirm-inversion-flip "
                        f"(#6073/#6074/#6075 carry user/escalated); STEP 1 remove={needed_removes}, "
                        f"STEP 2 add={needed_adds}"
                    ),
                    params={
                        "requires_flag": "--confirm-inversion-flip",
                        "step1_remove_edges": needed_removes,
                        "step2_add_edges": needed_adds,
                    },
                    mutates=False,
                    phase=50,
                )
            ],
            set(),
            set(),
        )

    # Verify STEP 1 removes + STEP 2 adds pass inversion guard AND Tarjan SCC before & after.
    simulate_edge_batch(
        live_edges,
        nodes=open_nodes,
        remove_edges=needed_removes,
        add_edges=needed_adds,
    )

    actions: list[PlannedAction] = []
    planned_removes: set[tuple[int, int]] = set()
    planned_adds: set[tuple[int, int]] = set()

    # STEP 1 (phase=10): Remove inverted edges FIRST
    for blocked_n, blocker_n in needed_removes:
        b_issue = snapshot.get_issue(blocked_n)
        r_issue = snapshot.get_issue(blocker_n)
        if b_issue is None or r_issue is None:
            continue
        safety = combine_safety_decisions(
            evaluate_issue_safety(
                b_issue,
                "remove_blocked_by",
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
                allow_user_escalated_override=True,
            ),
            evaluate_issue_safety(
                r_issue,
                "remove_blocked_by",
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
                allow_user_escalated_override=True,
            ),
        )
        actions.append(
            PlannedAction(
                playbook_id="P1.1",
                action_type="remove_blocked_by",
                issue_number=blocked_n,
                issue_id=b_issue.id,
                summary=f"P1.1 STEP 1: remove inverted edge #{blocked_n} blockedBy #{blocker_n}",
                params={
                    "blocked_issue": blocked_n,
                    "blocking_issue": blocker_n,
                    "blocked_issue_id": b_issue.id,
                    "blocking_issue_id": r_issue.id,
                    "step": 1,
                },
                mutates=True,
                safety=safety,
                phase=10,
            )
        )
        if safety.allowed:
            planned_removes.add((blocked_n, blocker_n))

    # Re-verify inversion guard with ONLY safety-approved removes before planning STEP 2 adds!
    check_lab_inversion_guard(live_edges, needed_adds, planned_removes)

    # STEP 2 (phase=20): Add corrected forward edges ONLY after STEP 1
    for blocked_n, blocker_n in needed_adds:
        b_issue = snapshot.get_issue(blocked_n)
        r_issue = snapshot.get_issue(blocker_n)
        if b_issue is None or r_issue is None:
            continue
        safety = combine_safety_decisions(
            evaluate_issue_safety(
                b_issue,
                "add_blocked_by",
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
                allow_user_escalated_override=True,
            ),
            evaluate_issue_safety(
                r_issue,
                "add_blocked_by",
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
                allow_user_escalated_override=True,
            ),
        )
        actions.append(
            PlannedAction(
                playbook_id="P1.1",
                action_type="add_blocked_by",
                issue_number=blocked_n,
                issue_id=b_issue.id,
                summary=f"P1.1 STEP 2: add corrected edge #{blocked_n} blockedBy #{blocker_n}",
                params={
                    "blocked_issue": blocked_n,
                    "blocking_issue": blocker_n,
                    "blocked_issue_id": b_issue.id,
                    "blocking_issue_id": r_issue.id,
                    "step": 2,
                },
                mutates=True,
                safety=safety,
                phase=20,
            )
        )
        if safety.allowed:
            planned_adds.add((blocked_n, blocker_n))

    return actions, planned_removes, planned_adds


def plan_p1_2(
    snapshot: GraphSnapshot,
    now_utc: datetime,
    cooldown_minutes: int = 15,
) -> list[PlannedAction]:
    """Plan P1.2 removal of all stale CLOSED `blockedBy` edges on open issues.

    Safety is evaluated on BOTH endpoints of each edge: the open blocked issue
    AND the CLOSED blocker itself (labels carried on its `IssueRef`, plus its
    full `IssueNode` when the snapshot has one). A protected blocker is never
    pruned — the edge is excluded from the plan and the exclusion is recorded
    as an `audit_only` plan record naming the protecting labels.
    """
    actions: list[PlannedAction] = []
    for issue in snapshot.open_issues():
        closed_blockers = sorted(issue.closed_blockers, key=lambda ref: ref.number)
        if not closed_blockers:
            continue
        issue_safety = evaluate_issue_safety(
            issue,
            "remove_blocked_by",
            now_utc=now_utc,
            cooldown_minutes=cooldown_minutes,
        )
        for blocker in closed_blockers:
            blocker_safety = evaluate_ref_safety(blocker, "remove_blocked_by")
            blocker_node = snapshot.get_issue(blocker.number)
            if blocker_node is not None:
                blocker_safety = combine_safety_decisions(
                    blocker_safety,
                    evaluate_issue_safety(
                        blocker_node,
                        "remove_blocked_by",
                        now_utc=now_utc,
                        cooldown_minutes=cooldown_minutes,
                    ),
                )
            if not blocker_safety.allowed:
                actions.append(
                    PlannedAction(
                        playbook_id="P1.2",
                        action_type="audit_only",
                        issue_number=issue.number,
                        issue_id=issue.id,
                        summary=(
                            f"P1.2: EXCLUDED stale CLOSED blocker #{blocker.number} on "
                            f"#{issue.number} from pruning — protected by "
                            f"{blocker_safety.stop_labels} ({blocker_safety.reason}); "
                            "protected endpoints are never pruned"
                        ),
                        params={
                            "blocked_issue": issue.number,
                            "blocking_issue": blocker.number,
                            "blocked_issue_id": issue.id,
                            "blocking_issue_id": blocker.id,
                            "blocker_closed_at": blocker.closed_at,
                            "excluded_from_plan": True,
                            "exclusion_reason": blocker_safety.reason,
                            "exclusion_violated_rules": blocker_safety.violated_rules,
                            "exclusion_stop_labels": blocker_safety.stop_labels,
                        },
                        mutates=False,
                        phase=50,
                    )
                )
                continue
            actions.append(
                PlannedAction(
                    playbook_id="P1.2",
                    action_type="remove_blocked_by",
                    issue_number=issue.number,
                    issue_id=issue.id,
                    summary=(
                        f"P1.2: prune stale CLOSED blocker #{blocker.number} from #{issue.number}"
                    ),
                    params={
                        "blocked_issue": issue.number,
                        "blocking_issue": blocker.number,
                        "blocked_issue_id": issue.id,
                        "blocking_issue_id": blocker.id,
                        "blocker_closed_at": blocker.closed_at,
                    },
                    mutates=True,
                    safety=combine_safety_decisions(issue_safety, blocker_safety),
                    phase=15,
                )
            )
    return actions


def plan_p1_3(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
    prior_planned_removes: set[tuple[int, int]] | None = None,
    prior_planned_adds: set[tuple[int, int]] | None = None,
    include_inversions: bool = False,
) -> list[PlannedAction]:
    """Plan P1.3 prose-only native dependency edges (52 Appendix E.1 + 4 book gates + 7 E.2 audit)."""
    p1_3 = manifest.get("p1_3") or {}
    live_edges = snapshot.open_blocked_by_edges()
    open_nodes = [i.number for i in snapshot.open_issues()]
    removes = set(prior_planned_removes or set())
    already_planned = set(prior_planned_adds or set())

    actions: list[PlannedAction] = []
    candidate_add_edges: list[tuple[int, int]] = []
    candidate_actions: list[PlannedAction] = []

    all_intra_repo = [
        *(p1_3.get("appendix_e1_edges") or []),
        *(p1_3.get("book_gates") or []),
    ]

    for entry in all_intra_repo:
        blocked_n = int(entry["blocked"])
        blocker_n = int(entry["blocker"])
        classification = str(entry.get("classification", "cycle-safe"))
        context = str(entry.get("context", ""))

        b_issue = snapshot.get_issue(blocked_n)
        r_issue = snapshot.get_issue(blocker_n)

        if (
            b_issue is None
            or r_issue is None
            or not b_issue.is_open
            or not r_issue.is_open
        ):
            actions.append(
                PlannedAction(
                    playbook_id="P1.3",
                    action_type="audit_only",
                    issue_number=blocked_n,
                    issue_id=b_issue.id if b_issue else "",
                    summary=(
                        f"P1.3: skip #{blocked_n} blockedBy #{blocker_n} — endpoint closed or absent "
                        f"({context})"
                    ),
                    params={
                        "blocked": blocked_n,
                        "blocker": blocker_n,
                        "skipped_reason": "endpoint_closed_or_absent",
                    },
                    mutates=False,
                    phase=50,
                )
            )
            continue

        if (blocked_n, blocker_n) in live_edges or (
            blocked_n,
            blocker_n,
        ) in already_planned:
            continue

        # Handle inversion-flagged edges (#6073 <- #6067/#6068):
        if classification == "inversion" and not include_inversions:
            # Check if inverted edges were already cleared live (or removed in P1.1)
            try:
                check_lab_inversion_guard(live_edges, [(blocked_n, blocker_n)], removes)
            except InversionGuardError as exc:
                actions.append(
                    PlannedAction(
                        playbook_id="P1.3",
                        action_type="audit_only",
                        issue_number=blocked_n,
                        issue_id=b_issue.id,
                        summary=f"P1.3: inversion guard held #{blocked_n} blockedBy #{blocker_n}: {exc}",
                        params={
                            "blocked": blocked_n,
                            "blocker": blocker_n,
                            "inversion_guard_held": True,
                        },
                        mutates=False,
                        phase=50,
                    )
                )
                continue

        safety = combine_safety_decisions(
            evaluate_issue_safety(
                b_issue,
                "add_blocked_by",
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
            ),
            evaluate_issue_safety(
                r_issue,
                "add_blocked_by",
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
            ),
        )
        act = PlannedAction(
            playbook_id="P1.3",
            action_type="add_blocked_by",
            issue_number=blocked_n,
            issue_id=b_issue.id,
            summary=f"P1.3: wire prose edge #{blocked_n} blockedBy #{blocker_n} ({context})",
            params={
                "blocked_issue": blocked_n,
                "blocking_issue": blocker_n,
                "blocked_issue_id": b_issue.id,
                "blocking_issue_id": r_issue.id,
                "context": context,
                "source_id": entry.get("id"),
            },
            mutates=True,
            safety=safety,
            phase=25,
        )
        candidate_actions.append(act)
        if safety.allowed or include_inversions:
            candidate_add_edges.append((blocked_n, blocker_n))

    # Run P1.1 inversion abort guard + pre & post Tarjan SCC 0-cycle gate over entire batch!
    if candidate_add_edges:
        simulate_edge_batch(
            live_edges,
            nodes=open_nodes,
            remove_edges=removes,
            add_edges=already_planned | set(candidate_add_edges),
        )

    actions.extend(candidate_actions)

    # Report all 7 Appendix E.2 cross-repo tracking entries cleanly without crashing.
    for xrepo in p1_3.get("appendix_e2_cross_repo") or []:
        actions.append(
            PlannedAction(
                playbook_id="P1.3",
                action_type="audit_only",
                issue_number=0,
                issue_id="",
                summary=(
                    f"P1.3 (Appendix E.2 cross-repo #{xrepo.get('id')}): "
                    f"{xrepo.get('blocked')} blockedBy {xrepo.get('blocker')} "
                    f"({xrepo.get('context', '')}) — cross-repo tracking record"
                ),
                params={
                    "cross_repo": True,
                    "blocked_ref": xrepo.get("blocked"),
                    "blocker_ref": xrepo.get("blocker"),
                    "context": xrepo.get("context", ""),
                },
                mutates=False,
                phase=55,
            )
        )

    return actions


def plan_p1_4(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
) -> list[PlannedAction]:
    """Plan P1.4 addition of `status/blocked` to live open-blocked issues lacking blocked labels."""
    p0_6 = manifest.get("p0_6") or {}
    umbrella_exceptions = {int(n) for n in (p0_6.get("umbrella_exceptions") or [1400])}
    known_labels = set(snapshot.labels_by_name) or None
    actions: list[PlannedAction] = []

    for issue in snapshot.open_issues():
        open_blockers = issue.open_blockers
        if not open_blockers:
            continue
        if issue.label_set & BLOCKED_EQUIVALENT_LABELS:
            continue
        if issue.number in umbrella_exceptions:
            actions.append(
                PlannedAction(
                    playbook_id="P1.4",
                    action_type="audit_only",
                    issue_number=issue.number,
                    issue_id=issue.id,
                    summary=(
                        f"P1.4: skip umbrella exception #{issue.number} (actively landing other slices)"
                    ),
                    params={"umbrella_exception": True},
                    mutates=False,
                    phase=50,
                )
            )
            continue
        if "status/in-progress" in issue.label_set:
            actions.append(
                PlannedAction(
                    playbook_id="P1.4",
                    action_type="audit_only",
                    issue_number=issue.number,
                    issue_id=issue.id,
                    summary=(
                        f"P1.4: defer #{issue.number} (wears status/in-progress; remediate via P0.6)"
                    ),
                    params={"delegate_to": "P0.6"},
                    mutates=False,
                    phase=50,
                )
            )
            continue

        safety = evaluate_issue_safety(
            issue,
            "add_labels",
            now_utc=now_utc,
            cooldown_minutes=cooldown_minutes,
            add_labels=["status/blocked"],
            known_repo_labels=known_labels,
        )
        blocker_refs = ", ".join(f"#{b.number}" for b in open_blockers)
        actions.append(
            PlannedAction(
                playbook_id="P1.4",
                action_type="add_labels",
                issue_number=issue.number,
                issue_id=issue.id,
                summary=f"P1.4: add status/blocked on #{issue.number} (open blockers: {blocker_refs})",
                params={
                    "add_labels": ["status/blocked"],
                    "open_blockers": [b.number for b in open_blockers],
                },
                mutates=True,
                safety=safety,
                phase=30,
            )
        )

    return actions


def plan_p1_edges(
    snapshot: GraphSnapshot,
    manifest: dict[str, Any],
    now_utc: datetime,
    cooldown_minutes: int = 15,
    include_p1_1: bool = True,
    confirm_inversion_flip: bool = False,
    include_p1_2: bool = True,
    include_p1_3: bool = True,
    include_inversions: bool = False,
    include_p1_4: bool = True,
) -> list[PlannedAction]:
    """Run all selected P1 DAG integrity planners with inversion and Tarjan SCC gates."""
    actions: list[PlannedAction] = []
    p1_1_removes: set[tuple[int, int]] = set()
    p1_1_adds: set[tuple[int, int]] = set()

    if include_p1_1:
        p1_1_acts, p1_1_removes, p1_1_adds = plan_p1_1(
            snapshot,
            manifest,
            now_utc=now_utc,
            cooldown_minutes=cooldown_minutes,
            confirm_inversion_flip=confirm_inversion_flip,
        )
        actions.extend(p1_1_acts)

    if include_p1_2:
        actions.extend(
            plan_p1_2(snapshot, now_utc=now_utc, cooldown_minutes=cooldown_minutes)
        )

    if include_p1_3:
        actions.extend(
            plan_p1_3(
                snapshot,
                manifest,
                now_utc=now_utc,
                cooldown_minutes=cooldown_minutes,
                prior_planned_removes=p1_1_removes,
                prior_planned_adds=p1_1_adds,
                include_inversions=include_inversions,
            )
        )

    if include_p1_4:
        actions.extend(
            plan_p1_4(
                snapshot, manifest, now_utc=now_utc, cooldown_minutes=cooldown_minutes
            )
        )

    return actions
