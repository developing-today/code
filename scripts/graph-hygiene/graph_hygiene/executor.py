"""Unified dry-run / apply execution engine, batch cap enforcer, and JSON audit logger."""

from __future__ import annotations

import json
from collections import Counter
from collections.abc import Iterable, Sequence
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

from .graphql_client import GitHubGraphQLClient, GraphQLError, PermissionBlockedError
from .models import (
    AuditRecord,
    ExecutionOutcome,
    GraphSnapshot,
    IssueRef,
    PlannedAction,
    SafetyDecision,
    utc_now_iso,
)
from .safety import (
    DEFAULT_BATCH_SIZE,
    DEFAULT_COOLDOWN_MINUTES,
    SafetyStopError,
    combine_safety_decisions,
    evaluate_issue_safety,
    evaluate_ref_safety,
    reject_projects_v2_operation,
    validate_batch_size,
    validate_cooldown_minutes,
    validate_label_mutation,
)
from .tarjan import (
    CycleViolationError,
    InversionGuardError,
    build_adjacency_from_edges,
    check_lab_inversion_guard,
    find_cycles,
    simulate_edge_batch,
)

SUPPORTED_MUTATING_ACTION_TYPES: frozenset[str] = frozenset(
    {
        "add_blocked_by",
        "remove_blocked_by",
        "add_sub_issue",
        "remove_sub_issue",
        "add_labels",
        "remove_labels",
        "replace_labels",
        "add_comment",
        "close_issue",
    }
)

_CO_ENDPOINT_PARAM_KEYS: tuple[str, ...] = (
    "blocked_issue",
    "blocking_issue",
    "parent_issue",
    "target_parent",
    "sub_issue",
    "previous_parent",
)


def _evaluate_co_endpoints(
    snapshot: GraphSnapshot,
    ref_by_number: dict[int, IssueRef],
    act: PlannedAction,
    *,
    now_utc: datetime,
    cooldown_minutes: int,
    allow_user_escalated_override: bool,
) -> list[SafetyDecision]:
    """Evaluate safety for every co-endpoint a mutating action acts on.

    A co-endpoint is resolved to its full `IssueNode` when the snapshot has one
    (ANY state — a CLOSED endpoint's labels stop a mutation exactly like an open
    one's), and otherwise to the `IssueRef` carried on some node's relation list,
    whose labels are evaluated with `evaluate_ref_safety`. This is the executor's
    defense-in-depth twin of the planners' per-endpoint evaluation: no mutating
    action executes against a protected endpoint even if its planner-supplied
    safety decision never looked at that endpoint.
    """
    decisions: list[SafetyDecision] = []
    checked: set[int] = {act.issue_number}
    for param_key in _CO_ENDPOINT_PARAM_KEYS:
        raw_co = act.params.get(param_key)
        if raw_co is None or isinstance(raw_co, bool):
            continue
        try:
            co_num = int(raw_co)
        except (TypeError, ValueError):
            continue
        if co_num in checked:
            continue
        checked.add(co_num)
        co_issue = snapshot.get_issue(co_num)
        if co_issue is not None:
            decisions.append(
                evaluate_issue_safety(
                    co_issue,
                    act.action_type,
                    now_utc=now_utc,
                    cooldown_minutes=cooldown_minutes,
                    allow_user_escalated_override=allow_user_escalated_override,
                )
            )
            continue
        co_ref = ref_by_number.get(co_num)
        if co_ref is not None:
            decisions.append(
                evaluate_ref_safety(
                    co_ref,
                    act.action_type,
                    allow_user_escalated_override=allow_user_escalated_override,
                )
            )
    return decisions


def _resolve_label_ids(
    snapshot: GraphSnapshot,
    label_names: Sequence[str],
) -> list[str]:
    ids: list[str] = []
    missing: list[str] = []
    for name in label_names:
        ref = snapshot.labels_by_name.get(name)
        if ref is None or not ref.id:
            missing.append(name)
        else:
            ids.append(ref.id)
    if missing:
        raise SafetyStopError(
            f"Cannot resolve GraphQL label node ID(s) for {missing!r} in snapshot label catalog."
        )
    return ids


def _execute_single_action(
    client: GitHubGraphQLClient,
    snapshot: GraphSnapshot,
    action: PlannedAction,
) -> dict[str, Any]:
    """Execute one verified mutating PlannedAction via GitHubGraphQLClient."""
    atype = action.action_type
    p = action.params

    if atype == "add_blocked_by":
        return client.add_blocked_by(
            blocked_issue_id=str(p["blocked_issue_id"]),
            blocking_issue_id=str(p["blocking_issue_id"]),
        )
    if atype == "remove_blocked_by":
        return client.remove_blocked_by(
            blocked_issue_id=str(p["blocked_issue_id"]),
            blocking_issue_id=str(p["blocking_issue_id"]),
        )
    if atype == "add_sub_issue":
        return client.add_sub_issue(
            parent_issue_id=str(p["parent_issue_id"]),
            sub_issue_id=str(p["sub_issue_id"]),
            replace_parent=bool(p.get("replace_parent", False)),
        )
    if atype == "remove_sub_issue":
        return client.remove_sub_issue(
            parent_issue_id=str(p["parent_issue_id"]),
            sub_issue_id=str(p["sub_issue_id"]),
        )
    if atype == "add_labels":
        add_names = list(p.get("add_labels") or [])
        validate_label_mutation(
            add_labels=add_names,
            known_repo_labels=set(snapshot.labels_by_name) or None,
        )
        add_ids = _resolve_label_ids(snapshot, add_names)
        return client.add_labels(action.issue_id, add_ids)
    if atype == "remove_labels":
        rem_names = list(p.get("remove_labels") or [])
        validate_label_mutation(remove_labels=rem_names)
        rem_ids = _resolve_label_ids(snapshot, rem_names)
        return client.remove_labels(action.issue_id, rem_ids)
    if atype == "replace_labels":
        add_names = list(p.get("add_labels") or [])
        rem_names = list(p.get("remove_labels") or [])
        validate_label_mutation(
            add_labels=add_names,
            remove_labels=rem_names,
            known_repo_labels=set(snapshot.labels_by_name) or None,
        )
        responses: dict[str, Any] = {}
        if add_names:
            responses["add"] = client.add_labels(
                action.issue_id, _resolve_label_ids(snapshot, add_names)
            )
        if rem_names:
            responses["remove"] = client.remove_labels(
                action.issue_id, _resolve_label_ids(snapshot, rem_names)
            )
        return responses
    if atype == "add_comment":
        return client.add_comment(action.issue_id, str(p["body"]))
    if atype == "close_issue":
        return client.close_issue(
            action.issue_id, state_reason=str(p.get("state_reason", "COMPLETED"))
        )

    raise ValueError(f"Unsupported mutating action_type: {atype!r}")


def run_plan(
    *,
    command: str,
    snapshot: GraphSnapshot,
    actions: Iterable[PlannedAction],
    apply: bool = False,
    client: GitHubGraphQLClient | None = None,
    batch_size: int = DEFAULT_BATCH_SIZE,
    cooldown_minutes: int = DEFAULT_COOLDOWN_MINUTES,
    only_issues: set[int] | None = None,
    audit_log_path: str | Path | None = None,
    now_utc: datetime | None = None,
    metadata: dict[str, Any] | None = None,
) -> AuditRecord:
    """Execute or dry-run a planned list of actions with strict safety, batch-cap, and Tarjan gates."""
    validate_batch_size(batch_size)
    validate_cooldown_minutes(cooldown_minutes)

    started_dt = now_utc or datetime.now(UTC)
    started_iso = utc_now_iso(started_dt)

    # Filter by --only-issue if requested
    filtered: list[PlannedAction] = []
    for act in actions:
        if only_issues is not None and act.issue_number not in only_issues:
            continue
        filtered.append(act)

    # Deterministic execution order: phase (removes before adds!), issue number, action type
    ordered = sorted(
        filtered,
        key=lambda a: (a.phase, a.issue_number, a.action_type, a.summary),
    )

    # Defense-in-depth: validate EVERY planned action_type, label mutation, and safety BEFORE loop.
    # Co-endpoint safety is re-evaluated for EVERY mutating action — not only when the
    # planner left safety=None, and not only for OPEN co-endpoints: the #1184 defect was a
    # pre-decided detachment whose CLOSED child carried user/escalated and was invisible
    # to the old open-only, safety=None-only re-check.
    known_labels = set(snapshot.labels_by_name) or None
    ref_by_number: dict[int, IssueRef] = {}
    for _node in snapshot.issues.values():
        for _ref in (*_node.blocked_by, *_node.blocking, *_node.sub_issues):
            ref_by_number.setdefault(_ref.number, _ref)
        if _node.parent is not None:
            ref_by_number.setdefault(_node.parent.number, _node.parent)
    for act in ordered:
        atype_low = act.action_type.lower()
        if "project_v2" in atype_low or "projectsv2" in atype_low:
            reject_projects_v2_operation(act.action_type)
        if act.mutates and act.action_type not in SUPPORTED_MUTATING_ACTION_TYPES:
            raise SafetyStopError(
                f"Unsupported mutating action_type: {act.action_type!r}"
            )
        if act.action_type in {"add_labels", "remove_labels", "replace_labels"}:
            validate_label_mutation(
                add_labels=act.params.get("add_labels") or (),
                remove_labels=act.params.get("remove_labels") or (),
                known_repo_labels=known_labels,
            )
        if act.mutates and act.safety is None:
            decisions: list[SafetyDecision] = []
            target_issue = snapshot.get_issue(act.issue_number)
            if target_issue is None:
                decisions.append(
                    SafetyDecision(
                        allowed=False,
                        violated_rules=["missing_target_issue"],
                        reason="target issue not found in snapshot",
                    )
                )
            else:
                decisions.append(
                    evaluate_issue_safety(
                        target_issue,
                        act.action_type,
                        now_utc=started_dt,
                        cooldown_minutes=cooldown_minutes,
                        add_labels=act.params.get("add_labels") or (),
                        remove_labels=act.params.get("remove_labels") or (),
                        known_repo_labels=known_labels,
                    )
                )
            decisions.extend(
                _evaluate_co_endpoints(
                    snapshot,
                    ref_by_number,
                    act,
                    now_utc=started_dt,
                    cooldown_minutes=cooldown_minutes,
                    allow_user_escalated_override=False,
                )
            )
            act.safety = combine_safety_decisions(*decisions)
        elif act.mutates:
            # Pre-decided action: re-check its co-endpoints against the stops its
            # planner decision may not have covered. The user/escalated override is
            # honored ONLY for P1.1 flip steps, the one path where an operator's
            # explicit --confirm-inversion-flip legitimately lifts it; every other
            # planner evaluates endpoints without the override, so the re-check
            # matches the planner's own semantics.
            confirmed_flip_step = act.playbook_id == "P1.1" and act.params.get(
                "step"
            ) in (1, 2)
            co_decisions = _evaluate_co_endpoints(
                snapshot,
                ref_by_number,
                act,
                now_utc=started_dt,
                cooldown_minutes=cooldown_minutes,
                allow_user_escalated_override=confirmed_flip_step,
            )
            if co_decisions:
                assert act.safety is not None
                act.safety = combine_safety_decisions(act.safety, *co_decisions)

    # Identify eligible mutating actions within batch cap so we can Tarjan-simulate the exact batch
    eligible_batch: list[PlannedAction] = []
    outcomes: list[ExecutionOutcome] = []
    eligible_ids: set[int] = set()

    for idx, act in enumerate(ordered):
        if not act.mutates:
            continue
        if act.safety is None or not act.safety.allowed:
            continue
        if len(eligible_batch) < batch_size:
            eligible_batch.append(act)
            eligible_ids.add(idx)

    # Run Tarjan SCC gate BEFORE and AFTER simulating edge mutations in eligible_batch
    live_edges = snapshot.open_blocked_by_edges()
    open_nodes = [i.number for i in snapshot.open_issues()]
    batch_removes = [
        (int(a.params["blocked_issue"]), int(a.params["blocking_issue"]))
        for a in eligible_batch
        if a.action_type == "remove_blocked_by"
    ]
    batch_adds = [
        (int(a.params["blocked_issue"]), int(a.params["blocking_issue"]))
        for a in eligible_batch
        if a.action_type == "add_blocked_by"
    ]

    if batch_removes or batch_adds:
        pre_cycles, post_cycles = simulate_edge_batch(
            live_edges,
            nodes=open_nodes,
            remove_edges=batch_removes,
            add_edges=batch_adds,
        )
    else:
        pre_cycles = find_cycles(snapshot.open_blocking_adjacency())
        post_cycles = list(pre_cycles)

    if apply and client is None and eligible_batch:
        raise RuntimeError(
            "--apply requires a live GitHubGraphQLClient (cannot apply in fixture-only mode)"
        )

    permission_blocked = False
    permission_error: dict[str, Any] | None = None
    current_live_edges: set[tuple[int, int]] = set(live_edges)
    p1_1_step1_failed = False

    for idx, act in enumerate(ordered):
        if not act.mutates:
            outcomes.append(
                ExecutionOutcome(
                    action=act,
                    status="audit_only",
                    detail=act.summary,
                )
            )
            continue

        if act.safety is None or not act.safety.allowed:
            outcomes.append(
                ExecutionOutcome(
                    action=act,
                    status="skipped_safety",
                    detail=act.safety.reason
                    if act.safety is not None
                    else "missing safety decision",
                )
            )
            continue

        if idx not in eligible_ids:
            outcomes.append(
                ExecutionOutcome(
                    action=act,
                    status="skipped_batch_cap",
                    detail=f"deferred by --batch-size {batch_size} cap",
                )
            )
            continue

        if not apply:
            outcomes.append(
                ExecutionOutcome(
                    action=act,
                    status="dry_run",
                    detail="eligible (dry-run; pass --apply to execute)",
                )
            )
            continue

        if permission_blocked:
            outcomes.append(
                ExecutionOutcome(
                    action=act,
                    status="permission_blocked",
                    detail="halted after earlier HTTP 403 / FORBIDDEN permission block",
                    error_type="PermissionBlockedError",
                )
            )
            continue

        # Runtime live-edge DAG & inversion guard BEFORE executing any add_blocked_by!
        if act.action_type == "add_blocked_by":
            b_num = int(act.params["blocked_issue"])
            r_num = int(act.params["blocking_issue"])
            if (
                act.playbook_id == "P1.1"
                and act.params.get("step") == 2
                and p1_1_step1_failed
            ):
                outcomes.append(
                    ExecutionOutcome(
                        action=act,
                        status="failed",
                        detail=(
                            f"Runtime DAG guard blocked P1.1 STEP 2 add_blocked_by(#{b_num}, #{r_num}): "
                            "earlier P1.1 STEP 1 remove_blocked_by failed"
                        ),
                        error_type="InversionGuardError",
                    )
                )
                continue
            try:
                check_lab_inversion_guard(current_live_edges, [(b_num, r_num)])
                simulate_edge_batch(
                    current_live_edges,
                    nodes=open_nodes,
                    add_edges=[(b_num, r_num)],
                    check_pre_cycles=False,
                )
            except (InversionGuardError, CycleViolationError) as exc:
                outcomes.append(
                    ExecutionOutcome(
                        action=act,
                        status="failed",
                        detail=f"Runtime DAG guard blocked add_blocked_by(#{b_num}, #{r_num}): {exc}",
                        error_type=type(exc).__name__,
                    )
                )
                continue

        assert client is not None
        try:
            resp = _execute_single_action(client, snapshot, act)
            if act.action_type == "remove_blocked_by":
                current_live_edges.discard(
                    (
                        int(act.params["blocked_issue"]),
                        int(act.params["blocking_issue"]),
                    )
                )
            elif act.action_type == "add_blocked_by":
                current_live_edges.add(
                    (
                        int(act.params["blocked_issue"]),
                        int(act.params["blocking_issue"]),
                    )
                )
            outcomes.append(
                ExecutionOutcome(
                    action=act,
                    status="applied",
                    detail="GraphQL mutation succeeded",
                    graphql_response=resp,
                )
            )
        except PermissionBlockedError as exc:
            permission_blocked = True
            permission_error = exc.to_dict()
            if (
                act.playbook_id == "P1.1"
                and act.action_type == "remove_blocked_by"
                and act.params.get("step") == 1
            ):
                p1_1_step1_failed = True
            outcomes.append(
                ExecutionOutcome(
                    action=act,
                    status="permission_blocked",
                    detail=str(exc),
                    error_type="PermissionBlockedError",
                )
            )
        except GraphQLError as exc:
            if (
                act.playbook_id == "P1.1"
                and act.action_type == "remove_blocked_by"
                and act.params.get("step") == 1
            ):
                p1_1_step1_failed = True
            outcomes.append(
                ExecutionOutcome(
                    action=act,
                    status="failed",
                    detail=str(exc),
                    error_type=type(exc).__name__,
                )
            )

    if apply:
        post_cycles = find_cycles(
            build_adjacency_from_edges(open_nodes, current_live_edges)
        )

    counts = dict(Counter(o.status for o in outcomes))
    counts["total_records"] = len(outcomes)
    finished_iso = utc_now_iso(now_utc) if now_utc is not None else utc_now_iso()

    record = AuditRecord(
        command=command,
        repo=snapshot.repo,
        mode="apply" if apply else "dry-run",
        started_at_utc=started_iso,
        finished_at_utc=finished_iso,
        batch_size=batch_size,
        cooldown_minutes=cooldown_minutes,
        pre_tarjan_cycles=pre_cycles,
        post_tarjan_cycles=post_cycles,
        counts=counts,
        permission_blocked=permission_blocked,
        permission_error=permission_error,
        outcomes=outcomes,
        metadata=metadata or {},
    )

    if audit_log_path is not None:
        out_path = Path(audit_log_path)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(
            json.dumps(record.to_dict(), indent=2) + "\n", encoding="utf-8"
        )

    return record
