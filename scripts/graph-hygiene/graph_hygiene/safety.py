"""Hard safety-stop, label taxonomy, queue/* mirror, cooldown, and batch-cap enforcement.

Policy sources:
- doc/agents/label-taxonomy.md (Rules 3-5, queue/* Supabase mirror rule)
- doc/agents/priority-model.md (canonical priority bands, expedite protection)
- doc/agents/priority-playbook.md (Standing Maintenance Rule #3)
- Live developing-today/code repo-labels.json (389 verified labels)
"""

from __future__ import annotations

from collections.abc import Sequence
from collections.abc import Set as AbstractSet
from datetime import datetime, timedelta

from .models import IssueNode, IssueRef, SafetyDecision

# 5-label hard safety stop set: automation NEVER mutates issues/PRs carrying these labels.
HARD_SAFETY_STOPS: frozenset[str] = frozenset(
    {
        "held",
        "user/owned",
        "do-not-merge",
        "do-not-auto-edit",
        "user/escalated",
    }
)

# Strictly un-overridable stops even if an explicit inversion-flip confirmation is passed.
ABSOLUTE_HARD_STOPS: frozenset[str] = frozenset(
    {
        "held",
        "user/owned",
        "do-not-merge",
        "do-not-auto-edit",
    }
)

# Intake/review label: never unilaterally close or re-decide; audit/report only.
REVIEW_GUARD_LABELS: frozenset[str] = frozenset({"user/review"})

# queue/* labels mirror Supabase task state and are NEVER mutated by graph-hygiene.
FORBIDDEN_MUTATION_LABEL_PREFIXES: tuple[str, ...] = ("queue/",)

# Priority and expedite labels must NEVER be added, removed, or overridden by graph-hygiene.
PROTECTED_PRIORITY_PREFIXES: tuple[str, ...] = ("priority/",)
PROTECTED_EXACT_LABELS: frozenset[str] = frozenset({"expedite"})

# Nonexistent or forbidden legacy labels that must NEVER be added.
FORBIDDEN_NEW_LABELS: frozenset[str] = frozenset(
    {
        "priority/medium",
        "priority/very-high",
        "status/waiting-ci",
        "status/stale",
        "status/in_progress",
    }
)

# Verified live status/* labels in developing-today/code (exact spellings from repo-labels.json).
VERIFIED_STATUS_LABELS: frozenset[str] = frozenset(
    {
        "status/awaiting-ci",
        "status/blocked",
        "status/claimed",
        "status/deferred",
        "status/done",
        "status/duplicate",
        "status/idea-tracked",
        "status/in-progress",
        "status/in-review",
        "status/in_progress",
        "status/needs-info",
        "status/needs-review",
        "status/needs-triage",
        "status/parked",
        "status/queued",
        "status/ready",
        "status/ready-to-merge",
        "status/superseded",
        "status/triaged",
        "status/waiting-dependency",
        "status/wontfix",
    }
)

# Canonical status/* targets allowed for assignment (excludes underscore drift status/in_progress).
CANONICAL_STATUS_TARGETS: frozenset[str] = VERIFIED_STATUS_LABELS - {
    "status/in_progress"
}

# Legacy colon/underscore status labels and their canonical replacements.
LEGACY_STATUS_NORMALIZATION_MAP: dict[str, str] = {
    "status:in-review": "status/in-review",
    "status:to-do": "status/triaged",
    "status:blocked": "status/blocked",
    "status:done": "status/done",
    "status/in_progress": "status/in-progress",
}

# Labels that indicate an issue is blocked or waiting on a dependency.
BLOCKED_EQUIVALENT_LABELS: frozenset[str] = frozenset(
    {
        "status/blocked",
        "status/waiting-dependency",
    }
)

MIN_BATCH_SIZE = 1
MAX_BATCH_SIZE = 25
DEFAULT_BATCH_SIZE = 25
DEFAULT_COOLDOWN_MINUTES = 15


class SafetyStopError(RuntimeError):
    """Raised when an operation violates a hard policy invariant (e.g. queue/* or ProjectsV2)."""


class ProjectsV2ForbiddenError(SafetyStopError):
    """Raised whenever any ProjectsV2 read/write field operation is requested."""


def validate_batch_size(batch_size: int) -> int:
    """Enforce hard batch-size cap 1 <= batch_size <= 25."""
    if not isinstance(batch_size, int) or isinstance(batch_size, bool):
        raise ValueError(f"batch-size must be an integer, got {batch_size!r}")  # noqa: TRY004
    if batch_size < MIN_BATCH_SIZE or batch_size > MAX_BATCH_SIZE:
        raise ValueError(
            f"batch-size must be between {MIN_BATCH_SIZE} and {MAX_BATCH_SIZE}, got {batch_size}"
        )
    return batch_size


def validate_cooldown_minutes(cooldown_minutes: int) -> int:
    """Validate non-negative active-lane cooldown in minutes."""
    if not isinstance(cooldown_minutes, int) or isinstance(cooldown_minutes, bool):
        raise ValueError(  # noqa: TRY004
            f"cooldown-minutes must be an integer, got {cooldown_minutes!r}"
        )
    if cooldown_minutes < 0:
        raise ValueError(f"cooldown-minutes must be >= 0, got {cooldown_minutes}")
    return cooldown_minutes


def reject_projects_v2_operation(operation: str) -> None:
    """Explicitly reject any GitHub ProjectsV2 field operation (Class [C] boundary)."""
    raise ProjectsV2ForbiddenError(
        f"ProjectsV2 operation {operation!r} is strictly forbidden: "
        "ProjectsV2 requires project/read:project scopes and is tracked as a Class [C] boundary."
    )


_PROTECTED_EXACT_LABELS_LOWER: frozenset[str] = frozenset(
    lbl.lower() for lbl in PROTECTED_EXACT_LABELS
)
_FORBIDDEN_NEW_LABELS_LOWER: frozenset[str] = frozenset(
    lbl.lower() for lbl in FORBIDDEN_NEW_LABELS
)


def validate_label_mutation(
    add_labels: Sequence[str] = (),
    remove_labels: Sequence[str] = (),
    known_repo_labels: AbstractSet[str] | None = None,
) -> None:
    """Fail-closed validation of any planned label additions or removals.

    Enforces:
    - ZERO leading/trailing whitespace or empty labels.
    - ZERO mutations on any `queue/*` label (case-insensitive; Supabase mirror rule).
    - ZERO mutations on any `priority/*` or `expedite` label (case-insensitive).
    - ZERO additions of nonexistent or legacy-forbidden labels (`status/waiting-ci`,
      `status/stale`, `status/in_progress`, `priority/medium`, `priority/very-high`).
    - Every added `status/*` label (case-insensitive prefix) must exact-match
      `CANONICAL_STATUS_TARGETS`.
    - When `known_repo_labels` is provided, every added label must exist in the repo.
    """
    for lbl in (*add_labels, *remove_labels):
        if not isinstance(lbl, str) or not lbl or lbl != lbl.strip():
            raise SafetyStopError(
                f"Invalid label {lbl!r}: labels must be non-empty strings without "
                "leading/trailing whitespace."
            )
        low = lbl.strip().lower()
        for prefix in FORBIDDEN_MUTATION_LABEL_PREFIXES:
            if low.startswith(prefix.lower()):
                raise SafetyStopError(
                    f"Forbidden mutation on Supabase mirror label {lbl!r}: "
                    "scripts/graph-hygiene/ MUST NEVER add or remove queue/* labels."
                )
        for prefix in PROTECTED_PRIORITY_PREFIXES:
            if low.startswith(prefix.lower()):
                raise SafetyStopError(
                    f"Forbidden mutation on protected priority label {lbl!r}: "
                    "automated graph hygiene must never override priority/* bands."
                )
        if low in _PROTECTED_EXACT_LABELS_LOWER:
            raise SafetyStopError(
                f"Forbidden mutation on owner-protected label {lbl!r}: "
                "automated graph hygiene must never override expedite."
            )

    for lbl in add_labels:
        low = lbl.strip().lower()
        if low in _FORBIDDEN_NEW_LABELS_LOWER:
            raise SafetyStopError(
                f"Forbidden target label {lbl!r}: nonexistent or legacy-banned label."
            )
        if low.startswith("status/") and lbl not in CANONICAL_STATUS_TARGETS:
            raise SafetyStopError(
                f"Unverified status/* target label {lbl!r}: not in verified repo allowlist."
            )
        if low.startswith("status:"):
            raise SafetyStopError(
                f"Forbidden legacy colon label addition {lbl!r}: normalize to status/* instead."
            )
        if known_repo_labels is not None and lbl not in known_repo_labels:
            raise SafetyStopError(
                f"Target label {lbl!r} does not exist in repository label catalog."
            )


def combine_safety_decisions(*decisions: SafetyDecision) -> SafetyDecision:
    """Combine multiple SafetyDecision evaluations (allowed ONLY when ALL are allowed)."""
    if not decisions or all(dec.allowed for dec in decisions):
        return SafetyDecision(allowed=True, reason="passed all safety checks")

    violated_rules: list[str] = []
    stop_labels: list[str] = []
    reasons: list[str] = []
    for dec in decisions:
        if dec.allowed:
            continue
        for rule in dec.violated_rules:
            if rule not in violated_rules:
                violated_rules.append(rule)
        for lbl in dec.stop_labels:
            if lbl not in stop_labels:
                stop_labels.append(lbl)
        if dec.reason and dec.reason not in reasons:
            reasons.append(dec.reason)
    return SafetyDecision(
        allowed=False,
        reason="; ".join(reasons) if reasons else "safety check failed",
        violated_rules=violated_rules,
        stop_labels=stop_labels,
    )


def evaluate_issue_safety(
    issue: IssueNode,
    action_type: str,
    now_utc: datetime,
    cooldown_minutes: int = DEFAULT_COOLDOWN_MINUTES,
    add_labels: Sequence[str] = (),
    remove_labels: Sequence[str] = (),
    known_repo_labels: AbstractSet[str] | None = None,
    allow_user_escalated_override: bool = False,
    allow_user_review_non_destructive: bool = False,
) -> SafetyDecision:
    """Evaluate all safety guards for mutating `issue`.

    Raises `SafetyStopError` immediately if a policy-forbidden label mutation (`queue/*`,
    `priority/*`, `expedite`, nonexistent `status/*`) is ever requested.
    Returns `SafetyDecision(allowed=False, ...)` when an issue is protected by hard
    safety-stop labels, `user/review`, or active-lane cooldown (or invalid/empty `updatedAt`).
    """
    # Always enforce hard label-mutation invariants first (fail-closed).
    if add_labels or remove_labels:
        validate_label_mutation(
            add_labels=add_labels,
            remove_labels=remove_labels,
            known_repo_labels=known_repo_labels,
        )

    if action_type in {"audit_only", "monitor_reconcile_needed"}:
        return SafetyDecision(allowed=True, reason="non-mutating audit record")

    violated_rules: list[str] = []
    labels = issue.label_set

    # 1. Hard safety-stop labels (5-label set)
    if allow_user_escalated_override:
        active_stops = sorted(labels & ABSOLUTE_HARD_STOPS)
    else:
        active_stops = sorted(labels & HARD_SAFETY_STOPS)

    if active_stops:
        violated_rules.append("hard_safety_stop")

    # 2. user/review guard
    has_user_review = bool(labels & REVIEW_GUARD_LABELS)
    if has_user_review:
        if action_type == "close_issue":
            violated_rules.append("user_review_no_autoclose")
        elif not allow_user_review_non_destructive:
            violated_rules.append("user_review_guard")

    # 3. Active-lane cooldown guard (default 15 minutes; fail-closed on invalid/empty updatedAt)
    if cooldown_minutes > 0:
        try:
            age = now_utc - issue.updated_at_dt
        except (ValueError, TypeError):
            violated_rules.append("cooldown_invalid_updated_at")
        else:
            if age < timedelta(minutes=cooldown_minutes):
                violated_rules.append(f"cooldown_active(<{cooldown_minutes}m)")

    if violated_rules:
        stop_labels = list(active_stops)
        if (
            any(r.startswith("user_review_") for r in violated_rules)
            and "user/review" not in stop_labels
        ):
            stop_labels.append("user/review")
        reason = "; ".join(violated_rules)
        return SafetyDecision(
            allowed=False,
            reason=reason,
            violated_rules=violated_rules,
            stop_labels=stop_labels,
        )

    return SafetyDecision(allowed=True, reason="passed all safety checks")


def evaluate_ref_safety(
    ref: IssueRef,
    action_type: str,
    allow_user_escalated_override: bool = False,
    allow_user_review_non_destructive: bool = False,
) -> SafetyDecision:
    """Evaluate the label guards for a related-issue endpoint known only as an `IssueRef`.

    Every planned mutation must evaluate the safety labels of the SPECIFIC endpoint it
    acts on — a sub-issue being detached, a blocker being pruned, a parent being
    detached from — not just the primary issue the plan is keyed on. Endpoints that
    are CLOSED (closed sub-issues, closed blockers) never appear as full `IssueNode`s
    in an open-issues snapshot, so their labels travel on the ref itself.

    This mirrors the label guards of `evaluate_issue_safety` (5-label hard safety
    stop + `user/review` guard, with the same override semantics). The active-lane
    cooldown is NOT evaluated here: refs carry no `updatedAt`, so cooldown stays
    enforced on the primary `IssueNode` endpoints, which every planner evaluates
    with `evaluate_issue_safety`.
    """
    if action_type in {"audit_only", "monitor_reconcile_needed"}:
        return SafetyDecision(allowed=True, reason="non-mutating audit record")

    violated_rules: list[str] = []
    labels = ref.label_set

    if allow_user_escalated_override:
        active_stops = sorted(labels & ABSOLUTE_HARD_STOPS)
    else:
        active_stops = sorted(labels & HARD_SAFETY_STOPS)

    if active_stops:
        violated_rules.append("hard_safety_stop")

    has_user_review = bool(labels & REVIEW_GUARD_LABELS)
    if has_user_review:
        if action_type == "close_issue":
            violated_rules.append("user_review_no_autoclose")
        elif not allow_user_review_non_destructive:
            violated_rules.append("user_review_guard")

    if violated_rules:
        stop_labels = list(active_stops)
        if (
            any(r.startswith("user_review_") for r in violated_rules)
            and "user/review" not in stop_labels
        ):
            stop_labels.append("user/review")
        return SafetyDecision(
            allowed=False,
            reason="; ".join(violated_rules),
            violated_rules=violated_rules,
            stop_labels=stop_labels,
        )

    return SafetyDecision(allowed=True, reason="passed all safety checks")
