"""Core data models for the issue graph hygiene toolkit."""

from __future__ import annotations

import json
from collections import deque
from dataclasses import dataclass, field, replace
from datetime import UTC, datetime
from pathlib import Path
from typing import Any


def parse_iso_utc(raw: str) -> datetime:
    """Parse an ISO-8601 UTC timestamp string into an aware UTC datetime."""
    if not isinstance(raw, str) or not raw.strip():
        raise ValueError(f"Invalid ISO-8601 timestamp: {raw!r}")
    cleaned = raw.strip()
    if cleaned.endswith("Z"):
        cleaned = cleaned[:-1] + "+00:00"
    dt = datetime.fromisoformat(cleaned)
    if dt.tzinfo is None:
        return dt.replace(tzinfo=UTC)
    return dt.astimezone(UTC)


def _require_dict(value: Any, context: str) -> dict[str, Any]:
    if not isinstance(value, dict):
        raise ValueError(f"{context} must be a JSON object, got {type(value).__name__}")  # noqa: TRY004
    return value


def _require_int_field(data: dict[str, Any], field_name: str, context: str) -> int:
    if field_name not in data:
        raise ValueError(f"{context} missing required integer field {field_name!r}")
    raw = data[field_name]
    if isinstance(raw, bool) or not isinstance(raw, int):
        raise ValueError(  # noqa: TRY004
            f"{context} field {field_name!r} must be an integer, got {raw!r}"
        )
    return raw


def _require_list(value: Any, context: str) -> list[Any]:
    if value is None:
        return []
    if not isinstance(value, list):
        raise ValueError(f"{context} must be a list, got {type(value).__name__}")  # noqa: TRY004
    return value


def utc_now_iso(now: datetime | None = None) -> str:
    """Return an ISO-8601 UTC string formatted with trailing Z."""
    dt = (now or datetime.now(UTC)).astimezone(UTC)
    return dt.replace(microsecond=0).isoformat().replace("+00:00", "Z")


@dataclass(frozen=True)
class LabelRef:
    """Repository label metadata including GraphQL node ID."""

    id: str
    name: str
    color: str = ""
    description: str = ""

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "name": self.name,
            "color": self.color,
            "description": self.description,
        }

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> LabelRef:
        obj = _require_dict(data, "Label entry")
        name = obj.get("name")
        if not isinstance(name, str) or not name:
            raise ValueError(
                f"Label entry missing non-empty string field 'name': {obj!r}"
            )
        return cls(
            id=str(obj.get("id") or ""),
            name=name,
            color=str(obj.get("color") or ""),
            description=str(obj.get("description") or ""),
        )


@dataclass(frozen=True)
class IssueRef:
    """Lightweight reference to a related issue (blocker, dependent, parent, child).

    Carries the endpoint's `labels` so planners and the executor can evaluate the
    hard safety-stop / review guards on the SPECIFIC endpoint an action acts on —
    including CLOSED endpoints (closed sub-issues, closed blockers) that never
    appear as full `IssueNode`s in an open-issues snapshot.
    """

    id: str
    number: int
    state: str
    title: str = ""
    closed_at: str | None = None
    labels: list[str] = field(default_factory=list)

    @property
    def is_open(self) -> bool:
        return self.state.upper() == "OPEN"

    @property
    def is_closed(self) -> bool:
        return self.state.upper() == "CLOSED"

    @property
    def label_set(self) -> frozenset[str]:
        return frozenset(self.labels)

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "number": self.number,
            "state": self.state,
            "title": self.title,
            "closed_at": self.closed_at,
            "labels": list(self.labels),
        }

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> IssueRef:
        obj = _require_dict(data, "IssueRef entry")
        number = _require_int_field(obj, "number", "IssueRef entry")
        return cls(
            id=str(obj.get("id") or ""),
            number=number,
            state=str(obj.get("state") or "OPEN").upper(),
            title=str(obj.get("title") or ""),
            closed_at=obj.get("closed_at") or obj.get("closedAt"),
            labels=[
                str(x) for x in _require_list(obj.get("labels"), "IssueRef.labels")
            ],
        )


@dataclass(frozen=True)
class CommentRef:
    """Lightweight representation of an issue comment (author may be None for ghost users)."""

    id: str
    author: str | None
    created_at: str
    body: str

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "author": self.author,
            "created_at": self.created_at,
            "body": self.body,
        }

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> CommentRef:
        obj = _require_dict(data, "CommentRef entry")
        author_raw = obj.get("author")
        if isinstance(author_raw, dict):
            author = author_raw.get("login")
        else:
            author = author_raw
        return cls(
            id=str(obj.get("id") or ""),
            author=str(author) if author is not None else None,
            created_at=str(obj.get("created_at") or obj.get("createdAt") or ""),
            body=str(obj.get("body") or ""),
        )


@dataclass
class IssueNode:
    """Full representation of a GitHub issue node in the dependency and hierarchy graph."""

    id: str
    number: int
    title: str
    state: str
    updated_at: str
    url: str = ""
    body: str = ""
    state_reason: str | None = None
    labels: list[str] = field(default_factory=list)
    assignees: list[str] = field(default_factory=list)
    blocked_by: list[IssueRef] = field(default_factory=list)
    blocking: list[IssueRef] = field(default_factory=list)
    parent: IssueRef | None = None
    sub_issues: list[IssueRef] = field(default_factory=list)
    sub_issues_total: int = 0
    sub_issues_completed: int = 0
    deps_open_blocked_by: int = 0
    deps_open_blocking: int = 0
    deps_total_blocked_by: int = 0
    deps_total_blocking: int = 0
    comments: list[CommentRef] = field(default_factory=list)

    @property
    def is_open(self) -> bool:
        return self.state.upper() == "OPEN"

    @property
    def is_closed(self) -> bool:
        return self.state.upper() == "CLOSED"

    @property
    def label_set(self) -> frozenset[str]:
        return frozenset(self.labels)

    @property
    def open_blockers(self) -> list[IssueRef]:
        return [ref for ref in self.blocked_by if ref.is_open]

    @property
    def closed_blockers(self) -> list[IssueRef]:
        return [ref for ref in self.blocked_by if ref.is_closed]

    @property
    def open_blocking(self) -> list[IssueRef]:
        return [ref for ref in self.blocking if ref.is_open]

    @property
    def open_sub_issues(self) -> list[IssueRef]:
        return [ref for ref in self.sub_issues if ref.is_open]

    @property
    def closed_sub_issues(self) -> list[IssueRef]:
        return [ref for ref in self.sub_issues if ref.is_closed]

    @property
    def updated_at_dt(self) -> datetime:
        return parse_iso_utc(self.updated_at)

    @property
    def status_labels(self) -> list[str]:
        return sorted(lbl for lbl in self.labels if lbl.startswith("status/"))

    @property
    def legacy_colon_status_labels(self) -> list[str]:
        return sorted(lbl for lbl in self.labels if lbl.startswith("status:"))

    @property
    def queue_labels(self) -> list[str]:
        return sorted(lbl for lbl in self.labels if lbl.startswith("queue/"))

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "number": self.number,
            "title": self.title,
            "state": self.state,
            "updated_at": self.updated_at,
            "url": self.url,
            "body": self.body,
            "state_reason": self.state_reason,
            "labels": list(self.labels),
            "assignees": list(self.assignees),
            "blocked_by": [ref.to_dict() for ref in self.blocked_by],
            "blocking": [ref.to_dict() for ref in self.blocking],
            "parent": self.parent.to_dict() if self.parent else None,
            "sub_issues": [ref.to_dict() for ref in self.sub_issues],
            "sub_issues_total": self.sub_issues_total,
            "sub_issues_completed": self.sub_issues_completed,
            "deps_open_blocked_by": self.deps_open_blocked_by,
            "deps_open_blocking": self.deps_open_blocking,
            "deps_total_blocked_by": self.deps_total_blocked_by,
            "deps_total_blocking": self.deps_total_blocking,
            "comments": [c.to_dict() for c in self.comments],
        }

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> IssueNode:
        obj = _require_dict(data, "Issue entry")
        number = _require_int_field(obj, "number", "Issue entry")
        blocked_by = [
            IssueRef.from_dict(x)
            for x in _require_list(obj.get("blocked_by"), "Issue.blocked_by")
        ]
        blocking = [
            IssueRef.from_dict(x)
            for x in _require_list(obj.get("blocking"), "Issue.blocking")
        ]
        sub_issues = [
            IssueRef.from_dict(x)
            for x in _require_list(obj.get("sub_issues"), "Issue.sub_issues")
        ]
        parent_raw = obj.get("parent")
        if parent_raw is None:
            parent = None
        elif isinstance(parent_raw, dict):
            parent = IssueRef.from_dict(parent_raw)
        else:
            raise ValueError(
                f"Issue.parent must be a JSON object or null, got {type(parent_raw).__name__}"
            )
        comments = [
            CommentRef.from_dict(c)
            for c in _require_list(obj.get("comments"), "Issue.comments")
        ]
        labels = [str(x) for x in _require_list(obj.get("labels"), "Issue.labels")]
        assignees = [
            str(x) for x in _require_list(obj.get("assignees"), "Issue.assignees")
        ]

        raw_updated_at = obj.get("updated_at")
        if raw_updated_at is None:
            raw_updated_at = obj.get("updatedAt")
        updated_at = str(raw_updated_at) if raw_updated_at is not None else ""

        return cls(
            id=str(obj.get("id") or f"I_{number}"),
            number=number,
            title=str(obj.get("title") or ""),
            state=str(obj.get("state") or "OPEN").upper(),
            updated_at=updated_at,
            url=str(obj.get("url") or ""),
            body=str(obj.get("body") or ""),
            state_reason=obj.get("state_reason") or obj.get("stateReason"),
            labels=labels,
            assignees=assignees,
            blocked_by=blocked_by,
            blocking=blocking,
            parent=parent,
            sub_issues=sub_issues,
            sub_issues_total=int(obj.get("sub_issues_total", len(sub_issues))),
            sub_issues_completed=int(
                obj.get(
                    "sub_issues_completed", sum(1 for s in sub_issues if s.is_closed)
                )
            ),
            deps_open_blocked_by=int(
                obj.get("deps_open_blocked_by", sum(1 for b in blocked_by if b.is_open))
            ),
            deps_open_blocking=int(
                obj.get("deps_open_blocking", sum(1 for b in blocking if b.is_open))
            ),
            deps_total_blocked_by=int(
                obj.get("deps_total_blocked_by", len(blocked_by))
            ),
            deps_total_blocking=int(obj.get("deps_total_blocking", len(blocking))),
            comments=comments,
        )


@dataclass
class GraphSnapshot:
    """In-memory snapshot of repository issues, labels, and optional pull requests."""

    repo: str
    captured_at_utc: str
    issues: dict[int, IssueNode] = field(default_factory=dict)
    labels_by_name: dict[str, LabelRef] = field(default_factory=dict)
    pull_requests: dict[int, dict[str, Any]] = field(default_factory=dict)

    def referenced_numbers_not_in_snapshot(self) -> list[int]:
        """Numbers appearing only as relation refs (blockedBy/blocking/parent/subIssues).

        These endpoints — typically CLOSED issues — have no `IssueNode` of their own,
        so their labels can only travel on their `IssueRef`s.
        """
        nums: set[int] = set()
        for node in self.issues.values():
            for ref in (*node.blocked_by, *node.blocking, *node.sub_issues):
                if ref.number not in self.issues:
                    nums.add(ref.number)
            if node.parent is not None and node.parent.number not in self.issues:
                nums.add(node.parent.number)
        return sorted(nums)

    def enrich_ref_labels(self, labels_by_number: dict[int, list[str]]) -> int:
        """Fill relation-ref labels from a targeted fetch; returns refs enriched.

        Only refs whose endpoint is absent as a full `IssueNode` are touched —
        node-backed endpoints are evaluated from their node, never from a ref copy.
        """
        if not labels_by_number:
            return 0
        enriched = 0

        def _fill(ref: IssueRef) -> IssueRef:
            nonlocal enriched
            if ref.number in self.issues or ref.number not in labels_by_number:
                return ref
            enriched += 1
            return replace(ref, labels=list(labels_by_number[ref.number]))

        for node in self.issues.values():
            node.blocked_by = [_fill(r) for r in node.blocked_by]
            node.blocking = [_fill(r) for r in node.blocking]
            node.sub_issues = [_fill(r) for r in node.sub_issues]
            if node.parent is not None:
                node.parent = _fill(node.parent)
        return enriched

    def open_issues(self) -> list[IssueNode]:
        return [self.issues[n] for n in sorted(self.issues) if self.issues[n].is_open]

    def get_issue(self, number: int) -> IssueNode | None:
        return self.issues.get(number)

    def open_blocked_by_edges(self) -> set[tuple[int, int]]:
        """Return all open->open (blocked_issue, blocker_issue) edges.

        Every tuple (blocked, blocker) means `blocked` is natively blockedBy `blocker`
        and both endpoints are OPEN.
        """
        edges: set[tuple[int, int]] = set()
        for issue in self.open_issues():
            for blocker in issue.open_blockers:
                edges.add((issue.number, blocker.number))
        return edges

    def open_blocking_adjacency(self) -> dict[int, set[int]]:
        """Return directed adjacency map `blocker -> {blocked}` across all open issues."""
        adj: dict[int, set[int]] = {issue.number: set() for issue in self.open_issues()}
        for blocked, blocker in self.open_blocked_by_edges():
            adj.setdefault(blocker, set()).add(blocked)
            adj.setdefault(blocked, set())
        return adj

    def transitive_unlocks(self, root_number: int) -> tuple[list[int], list[int]]:
        """Compute (direct_open_dependents, transitive_open_dependents) unlocked by root."""
        adj = self.open_blocking_adjacency()
        direct = sorted(adj.get(root_number, set()))
        visited: set[int] = set()
        queue: deque[int] = deque(direct)
        while queue:
            cur = queue.popleft()
            if cur in visited or cur == root_number:
                continue
            visited.add(cur)
            for nxt in adj.get(cur, set()):
                if nxt not in visited and nxt != root_number:
                    queue.append(nxt)
        return direct, sorted(visited)

    def to_dict(self) -> dict[str, Any]:
        return {
            "repo": self.repo,
            "captured_at_utc": self.captured_at_utc,
            "issues": [self.issues[n].to_dict() for n in sorted(self.issues)],
            "labels": [
                self.labels_by_name[k].to_dict() for k in sorted(self.labels_by_name)
            ],
            "pull_requests": [
                self.pull_requests[n] for n in sorted(self.pull_requests)
            ],
        }

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> GraphSnapshot:
        root = _require_dict(data, "Fixture JSON root")

        issues: dict[int, IssueNode] = {}
        raw_issues = root.get("issues")
        if raw_issues is None:
            issue_items: list[Any] = []
        elif isinstance(raw_issues, dict):
            issue_items = list(raw_issues.values())
        elif isinstance(raw_issues, list):
            issue_items = raw_issues
        else:
            raise ValueError(
                f"Fixture 'issues' must be a list or object, got {type(raw_issues).__name__}"
            )
        for item in issue_items:
            node = IssueNode.from_dict(item)
            issues[node.number] = node

        labels_by_name: dict[str, LabelRef] = {}
        raw_labels = root.get("labels")
        if raw_labels is None:
            pass
        elif isinstance(raw_labels, dict):
            for name, val in raw_labels.items():
                if isinstance(val, dict):
                    labels_by_name[name] = LabelRef.from_dict({"name": name, **val})
                else:
                    labels_by_name[name] = LabelRef(id=str(val), name=str(name))
        elif isinstance(raw_labels, list):
            for item in raw_labels:
                ref = LabelRef.from_dict(item)
                labels_by_name[ref.name] = ref
        else:
            raise ValueError(
                f"Fixture 'labels' must be a list or object, got {type(raw_labels).__name__}"
            )

        pull_requests: dict[int, dict[str, Any]] = {}
        raw_prs = root.get("pull_requests")
        if raw_prs is None:
            pass
        elif isinstance(raw_prs, dict):
            for k, v in raw_prs.items():
                pr_obj = _require_dict(v, "Pull request entry")
                try:
                    pr_num = int(k)
                except (TypeError, ValueError) as exc:
                    raise ValueError(
                        f"Pull request map key must be an integer, got {k!r}"
                    ) from exc
                pull_requests[pr_num] = dict(pr_obj)
        elif isinstance(raw_prs, list):
            for pr in raw_prs:
                pr_obj = _require_dict(pr, "Pull request entry")
                pr_num = _require_int_field(pr_obj, "number", "Pull request entry")
                pull_requests[pr_num] = dict(pr_obj)
        else:
            raise ValueError(
                f"Fixture 'pull_requests' must be a list or object, got {type(raw_prs).__name__}"
            )

        return cls(
            repo=str(root.get("repo") or "developing-today/code"),
            captured_at_utc=str(root.get("captured_at_utc") or utc_now_iso()),
            issues=issues,
            labels_by_name=labels_by_name,
            pull_requests=pull_requests,
        )

    @classmethod
    def load_fixture(cls, path: str | Path) -> GraphSnapshot:
        raw = json.loads(Path(path).read_text(encoding="utf-8"))
        return cls.from_dict(raw)


@dataclass
class SafetyDecision:
    """Result of evaluating hard safety-stops, review guards, and cooldown policy."""

    allowed: bool
    reason: str
    violated_rules: list[str] = field(default_factory=list)
    stop_labels: list[str] = field(default_factory=list)

    def to_dict(self) -> dict[str, Any]:
        return {
            "allowed": self.allowed,
            "reason": self.reason,
            "violated_rules": list(self.violated_rules),
            "stop_labels": list(self.stop_labels),
        }


@dataclass
class PlannedAction:
    """Single planned GraphQL mutation or non-mutating audit finding."""

    playbook_id: str
    action_type: str
    issue_number: int
    issue_id: str
    summary: str
    params: dict[str, Any] = field(default_factory=dict)
    reversible: bool = True
    mutates: bool = True
    safety: SafetyDecision | None = None
    phase: int = 30

    def to_dict(self) -> dict[str, Any]:
        return {
            "playbook_id": self.playbook_id,
            "action_type": self.action_type,
            "issue_number": self.issue_number,
            "issue_id": self.issue_id,
            "summary": self.summary,
            "params": self.params,
            "reversible": self.reversible,
            "mutates": self.mutates,
            "safety": self.safety.to_dict() if self.safety else None,
            "phase": self.phase,
        }


@dataclass
class ExecutionOutcome:
    """Outcome of running or dry-running a single PlannedAction."""

    action: PlannedAction
    status: str
    detail: str = ""
    graphql_response: dict[str, Any] | None = None
    error_type: str | None = None

    def to_dict(self) -> dict[str, Any]:
        return {
            "action": self.action.to_dict(),
            "status": self.status,
            "detail": self.detail,
            "graphql_response": self.graphql_response,
            "error_type": self.error_type,
        }


@dataclass
class AuditRecord:
    """Structured audit log written for every dry-run or live apply execution."""

    command: str
    repo: str
    mode: str
    started_at_utc: str
    finished_at_utc: str
    batch_size: int
    cooldown_minutes: int
    pre_tarjan_cycles: list[list[int]]
    post_tarjan_cycles: list[list[int]]
    counts: dict[str, int]
    permission_blocked: bool
    permission_error: dict[str, Any] | None
    outcomes: list[ExecutionOutcome]
    metadata: dict[str, Any] = field(default_factory=dict)

    def to_dict(self) -> dict[str, Any]:
        return {
            "command": self.command,
            "repo": self.repo,
            "mode": self.mode,
            "started_at_utc": self.started_at_utc,
            "finished_at_utc": self.finished_at_utc,
            "batch_size": self.batch_size,
            "cooldown_minutes": self.cooldown_minutes,
            "pre_tarjan_cycles": self.pre_tarjan_cycles,
            "post_tarjan_cycles": self.post_tarjan_cycles,
            "counts": self.counts,
            "permission_blocked": self.permission_blocked,
            "permission_error": self.permission_error,
            "metadata": self.metadata,
            "outcomes": [o.to_dict() for o in self.outcomes],
        }
