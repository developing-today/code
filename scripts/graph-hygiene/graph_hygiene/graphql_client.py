"""GitHub GraphQL client invoking `gh api graphql --input -` with manual cursor pagination.

Verified against GitHub's GraphQL schema (2026-11-30):
- All 8 mutations (`addBlockedBy`, `removeBlockedBy`, `addSubIssue`, `removeSubIssue`,
  `addLabelsToLabelable`, `removeLabelsFromLabelable`, `addComment`, `closeIssue`)
  are GA without requiring any `GraphQL-Features` preview header.
- Manual cursor pagination avoids `gh api --paginate` multi-object stdout JSON errors
  and inner-connection `pageInfo` ambiguity.
- Secondary per-issue pagination automatically runs whenever an inner connection
  (`labels`, `blockedBy`, `blocking`, `subIssues`) reports `pageInfo.hasNextPage == True`.
- Relation-ref labels (needed to evaluate safety on CLOSED endpoints) are fetched via
  targeted aliased label-only queries (`fetch_labels_for_numbers`), never nested in the
  page query — nesting them exceeds GitHub's 500,000 possible-node limit.
- Defensive null guards protect against nullable `parent`, `labels`, `comments.nodes[].author`,
  and `connection.nodes` entries.
"""

from __future__ import annotations

import json
import re
import subprocess
from collections.abc import Callable, Sequence
from typing import Any

from .models import (
    CommentRef,
    GraphSnapshot,
    IssueNode,
    IssueRef,
    LabelRef,
    utc_now_iso,
)

_AUTH_RE = re.compile(
    r"(HTTP 401|Bad credentials|not logged into any GitHub hosts|authentication required)",
    re.IGNORECASE,
)
_RATE_LIMIT_RE = re.compile(
    r"(RATE_LIMITED|HTTP 429|API rate limit exceeded|secondary rate limit|rate limit)",
    re.IGNORECASE,
)
_PERMISSION_RE = re.compile(
    r"(HTTP 403|Resource not accessible by integration|not allowed by policy|"
    r"FORBIDDEN|INSUFFICIENT_SCOPES|OAuth App access restrictions|Must have push access)",
    re.IGNORECASE,
)
_NOT_FOUND_RE = re.compile(
    r"(NOT_FOUND|HTTP 404|Could not resolve to an Issue|Not Found)",
    re.IGNORECASE,
)

VALID_CLOSE_REASONS: frozenset[str] = frozenset(
    {"COMPLETED", "NOT_PLANNED", "DUPLICATE"}
)


class GraphQLError(RuntimeError):
    """Base error for GraphQL / gh CLI execution failures."""

    def __init__(
        self,
        message: str,
        *,
        returncode: int = 1,
        stdout: str = "",
        stderr: str = "",
        payload: dict[str, Any] | None = None,
        errors: list[dict[str, Any]] | None = None,
    ) -> None:
        super().__init__(message)
        self.returncode = returncode
        self.stdout = stdout
        self.stderr = stderr
        self.payload = payload or {}
        self.errors = errors or []

    def to_dict(self) -> dict[str, Any]:
        return {
            "error_type": type(self).__name__,
            "message": str(self),
            "returncode": self.returncode,
            "stderr": self.stderr.strip(),
            "errors": self.errors,
        }


class PermissionBlockedError(GraphQLError):
    """Raised on HTTP 403 / FORBIDDEN / INSUFFICIENT_SCOPES / integration proxy blocks."""


class RateLimitError(GraphQLError):
    """Raised on GraphQL RATE_LIMITED / HTTP 429 / secondary rate limits."""


class AuthError(GraphQLError):
    """Raised on HTTP 401 / Bad credentials / unauthenticated gh CLI."""


class NotFoundError(GraphQLError):
    """Raised on GraphQL NOT_FOUND / HTTP 404."""


def classify_gh_error(
    returncode: int,
    stdout: str,
    stderr: str,
) -> tuple[dict[str, Any], GraphQLError | None]:
    """Parse `gh api graphql` output defensively and classify any error cleanly.

    Always attempts to parse `stdout` as JSON even when `returncode != 0`, and checks
    BOTH `returncode != 0` and `bool(payload.get("errors"))`.
    """
    payload: dict[str, Any] = {}
    parse_error: str | None = None
    stripped_out = (stdout or "").strip()
    if stripped_out:
        try:
            parsed = json.loads(stripped_out)
            if isinstance(parsed, dict):
                payload = parsed
            else:
                parse_error = (
                    f"Expected JSON object from gh api, got {type(parsed).__name__}"
                )
        except json.JSONDecodeError as exc:
            parse_error = f"Invalid JSON from gh api: {exc}"

    raw_errors = payload.get("errors")
    if isinstance(raw_errors, list):
        errors: list[dict[str, Any]] = [
            e if isinstance(e, dict) else {"message": str(e)} for e in raw_errors
        ]
    elif raw_errors is not None and raw_errors != "":
        errors = [{"message": str(raw_errors)}]
    else:
        errors = []

    if returncode == 0 and not errors and parse_error is None:
        return payload, None

    error_types = {str(e.get("type", "")).upper() for e in errors}
    error_messages = [str(e.get("message", "")) for e in errors if e.get("message")]
    rest_message = str(payload.get("message") or "")
    rest_status = str(payload.get("status") or "")
    combined = " | ".join(
        part
        for part in [
            rest_message,
            *error_messages,
            (stderr or "").strip(),
            parse_error or "",
        ]
        if part
    )
    summary = combined or f"gh api graphql failed with exit code {returncode}"

    common_kwargs = {
        "returncode": returncode,
        "stdout": stdout or "",
        "stderr": stderr or "",
        "payload": payload,
        "errors": errors,
    }

    if _AUTH_RE.search(combined) or rest_status == "401":
        return payload, AuthError(summary, **common_kwargs)

    if (
        "RATE_LIMITED" in error_types
        or _RATE_LIMIT_RE.search(combined)
        or rest_status == "429"
    ):
        return payload, RateLimitError(summary, **common_kwargs)

    if (
        "FORBIDDEN" in error_types
        or "INSUFFICIENT_SCOPES" in error_types
        or rest_status == "403"
        or _PERMISSION_RE.search(combined)
    ):
        return payload, PermissionBlockedError(summary, **common_kwargs)

    if (
        "NOT_FOUND" in error_types
        or rest_status == "404"
        or _NOT_FOUND_RE.search(combined)
    ):
        return payload, NotFoundError(summary, **common_kwargs)

    return payload, GraphQLError(summary, **common_kwargs)


LABELS_PAGE_QUERY = """
query ($owner: String!, $name: String!, $endCursor: String) {
  repository(owner: $owner, name: $name) {
    labels(first: 100, after: $endCursor) {
      pageInfo {
        hasNextPage
        endCursor
      }
      nodes {
        id
        name
        color
        description
      }
    }
  }
}
"""

OPEN_ISSUES_PAGE_QUERY = """
query ($owner: String!, $name: String!, $endCursor: String) {
  repository(owner: $owner, name: $name) {
    issues(states: [OPEN], first: 100, after: $endCursor, orderBy: {field: CREATED_AT, direction: ASC}) {
      pageInfo {
        hasNextPage
        endCursor
      }
      nodes {
        id
        number
        title
        state
        stateReason
        updatedAt
        url
        body
        assignees(first: 20) {
          nodes {
            login
          }
        }
        labels(first: 100) {
          pageInfo {
            hasNextPage
            endCursor
          }
          nodes {
            id
            name
          }
        }
        blockedBy(first: 100) {
          pageInfo {
            hasNextPage
            endCursor
          }
          nodes {
            id
            number
            state
            title
            closedAt
          }
        }
        blocking(first: 100) {
          pageInfo {
            hasNextPage
            endCursor
          }
          nodes {
            id
            number
            state
            title
            closedAt
          }
        }
        parent {
          id
          number
          state
          title
        }
        subIssues(first: 100) {
          pageInfo {
            hasNextPage
            endCursor
          }
          nodes {
            id
            number
            state
            title
            closedAt
          }
        }
        subIssuesSummary {
          total
          completed
          percentCompleted
        }
        issueDependenciesSummary {
          blockedBy
          blocking
          totalBlockedBy
          totalBlocking
        }
      }
    }
  }
}
"""

OPEN_PRS_PAGE_QUERY = """
query ($owner: String!, $name: String!, $endCursor: String) {
  repository(owner: $owner, name: $name) {
    pullRequests(states: [OPEN], first: 100, after: $endCursor) {
      pageInfo {
        hasNextPage
        endCursor
      }
      nodes {
        id
        number
        title
        state
        isDraft
        updatedAt
        url
        labels(first: 50) {
          nodes {
            name
          }
        }
      }
    }
  }
}
"""

INNER_CONNECTION_QUERIES: dict[str, str] = {
    "labels": """
query ($owner: String!, $name: String!, $number: Int!, $endCursor: String) {
  repository(owner: $owner, name: $name) {
    issue(number: $number) {
      labels(first: 100, after: $endCursor) {
        pageInfo { hasNextPage endCursor }
        nodes { id name }
      }
    }
  }
}
""",
    "blockedBy": """
query ($owner: String!, $name: String!, $number: Int!, $endCursor: String) {
  repository(owner: $owner, name: $name) {
    issue(number: $number) {
      blockedBy(first: 100, after: $endCursor) {
        pageInfo { hasNextPage endCursor }
        nodes { id number state title closedAt labels(first: 100) { nodes { name } } }
      }
    }
  }
}
""",
    "blocking": """
query ($owner: String!, $name: String!, $number: Int!, $endCursor: String) {
  repository(owner: $owner, name: $name) {
    issue(number: $number) {
      blocking(first: 100, after: $endCursor) {
        pageInfo { hasNextPage endCursor }
        nodes { id number state title closedAt labels(first: 100) { nodes { name } } }
      }
    }
  }
}
""",
    "subIssues": """
query ($owner: String!, $name: String!, $number: Int!, $endCursor: String) {
  repository(owner: $owner, name: $name) {
    issue(number: $number) {
      subIssues(first: 100, after: $endCursor) {
        pageInfo { hasNextPage endCursor }
        nodes { id number state title closedAt labels(first: 100) { nodes { name } } }
      }
    }
  }
}
""",
}

ADD_BLOCKED_BY_MUTATION = """
mutation ($issueId: ID!, $blockingIssueId: ID!) {
  addBlockedBy(input: { issueId: $issueId, blockingIssueId: $blockingIssueId }) {
    issue { id number }
    blockingIssue { id number }
  }
}
"""

REMOVE_BLOCKED_BY_MUTATION = """
mutation ($issueId: ID!, $blockingIssueId: ID!) {
  removeBlockedBy(input: { issueId: $issueId, blockingIssueId: $blockingIssueId }) {
    issue { id number }
    blockingIssue { id number }
  }
}
"""

ADD_SUB_ISSUE_MUTATION = """
mutation ($issueId: ID!, $subIssueId: ID!, $replaceParent: Boolean!) {
  addSubIssue(input: { issueId: $issueId, subIssueId: $subIssueId, replaceParent: $replaceParent }) {
    issue { id number }
    subIssue { id number }
  }
}
"""

REMOVE_SUB_ISSUE_MUTATION = """
mutation ($issueId: ID!, $subIssueId: ID!) {
  removeSubIssue(input: { issueId: $issueId, subIssueId: $subIssueId }) {
    issue { id number }
    subIssue { id number }
  }
}
"""

ADD_LABELS_MUTATION = """
mutation ($labelableId: ID!, $labelIds: [ID!]!) {
  addLabelsToLabelable(input: { labelableId: $labelableId, labelIds: $labelIds }) {
    labelable {
      ... on Issue {
        id
        number
        labels(first: 100) {
          nodes { id name }
        }
      }
    }
  }
}
"""

REMOVE_LABELS_MUTATION = """
mutation ($labelableId: ID!, $labelIds: [ID!]!) {
  removeLabelsFromLabelable(input: { labelableId: $labelableId, labelIds: $labelIds }) {
    labelable {
      ... on Issue {
        id
        number
        labels(first: 100) {
          nodes { id name }
        }
      }
    }
  }
}
"""

ADD_COMMENT_MUTATION = """
mutation ($subjectId: ID!, $body: String!) {
  addComment(input: { subjectId: $subjectId, body: $body }) {
    commentEdge {
      node {
        id
        url
        createdAt
      }
    }
  }
}
"""

CLOSE_ISSUE_MUTATION = """
mutation ($issueId: ID!, $stateReason: IssueClosedStateReason!) {
  closeIssue(input: { issueId: $issueId, stateReason: $stateReason }) {
    issue {
      id
      number
      state
      stateReason
      url
    }
  }
}
"""


def _safe_nodes(connection: Any) -> list[dict[str, Any]]:
    if not isinstance(connection, dict):
        return []
    nodes = connection.get("nodes")
    if not isinstance(nodes, list):
        return []
    return [n for n in nodes if isinstance(n, dict)]


def _safe_int(value: Any, default: int) -> int:
    if value is None or isinstance(value, bool):
        return default
    try:
        return int(value)
    except (TypeError, ValueError):
        return default


def _has_valid_number(raw: Any) -> bool:
    if not isinstance(raw, dict):
        return False
    num = raw.get("number")
    if num is None or isinstance(num, bool):
        return False
    try:
        int(num)
    except (TypeError, ValueError):
        return False
    return True


def _parse_issue_ref(raw: dict[str, Any]) -> IssueRef:
    label_nodes = _safe_nodes(raw.get("labels"))
    return IssueRef(
        id=str(raw.get("id") or ""),
        number=int(raw["number"]),
        state=str(raw.get("state") or "OPEN").upper(),
        title=str(raw.get("title") or ""),
        closed_at=raw.get("closedAt") or raw.get("closed_at"),
        labels=[str(n["name"]) for n in label_nodes if n.get("name")],
    )


def _parse_comment(raw: dict[str, Any]) -> CommentRef:
    author_obj = raw.get("author")
    author = author_obj.get("login") if isinstance(author_obj, dict) else None
    return CommentRef(
        id=str(raw.get("id") or ""),
        author=str(author) if author is not None else None,
        created_at=str(raw.get("createdAt") or ""),
        body=str(raw.get("body") or ""),
    )


class GitHubGraphQLClient:
    """Thin, testable GitHub GraphQL client backed by `gh api graphql --input -`."""

    def __init__(
        self,
        repo: str = "developing-today/code",
        gh_bin: str = "gh",
        runner: Callable[..., subprocess.CompletedProcess[str]] | None = None,
        timeout_seconds: float = 60.0,
    ) -> None:
        if "/" not in repo or repo.count("/") != 1:
            raise ValueError(f"Repository must be in 'owner/name' format, got {repo!r}")
        self.repo = repo
        self.owner, self.name = repo.split("/", 1)
        self.gh_bin = gh_bin
        self._runner = runner
        self.timeout_seconds = float(timeout_seconds)

    def execute(
        self, query: str, variables: dict[str, Any] | None = None
    ) -> dict[str, Any]:
        """Execute a GraphQL query or mutation via `gh api graphql --input -`."""
        cmd = [self.gh_bin, "api", "graphql", "--input", "-"]
        body = json.dumps({"query": query, "variables": variables or {}})
        try:
            if self._runner is not None:
                proc = self._runner(
                    cmd,
                    input=body,
                    capture_output=True,
                    text=True,
                    check=False,
                )
            else:
                proc = subprocess.run(
                    cmd,
                    input=body,
                    capture_output=True,
                    text=True,
                    check=False,
                    timeout=self.timeout_seconds,
                )
        except subprocess.TimeoutExpired as exc:
            raise GraphQLError(
                f"gh api graphql timed out after {exc.timeout}s",
                returncode=124,
            ) from exc
        except OSError as exc:
            raise GraphQLError(
                f"Failed to execute {self.gh_bin!r}: {exc}",
                returncode=127,
            ) from exc
        payload, err = classify_gh_error(proc.returncode, proc.stdout, proc.stderr)
        if err is not None:
            raise err
        data = payload.get("data")
        if not isinstance(data, dict):
            raise GraphQLError(
                "GraphQL response missing 'data' object",
                returncode=proc.returncode,
                stdout=proc.stdout,
                stderr=proc.stderr,
                payload=payload,
            )
        return data

    def _paginate_inner_connection(
        self,
        issue_number: int,
        field_name: str,
        start_cursor: str,
    ) -> list[dict[str, Any]]:
        """Continue paginating an inner issue connection when pageInfo.hasNextPage is True."""
        query = INNER_CONNECTION_QUERIES[field_name]
        collected: list[dict[str, Any]] = []
        seen_cursors: set[str] = {start_cursor}
        cursor: str | None = start_cursor
        while cursor:
            data = self.execute(
                query,
                {
                    "owner": self.owner,
                    "name": self.name,
                    "number": issue_number,
                    "endCursor": cursor,
                },
            )
            repo_obj = data.get("repository") or {}
            issue_obj = repo_obj.get("issue") or {}
            conn = issue_obj.get(field_name) or {}
            collected.extend(_safe_nodes(conn))
            page_info = conn.get("pageInfo") or {}
            if page_info.get("hasNextPage") and page_info.get("endCursor"):
                next_cursor = str(page_info["endCursor"])
                if next_cursor in seen_cursors:
                    raise GraphQLError(
                        f"Pagination cursor cycle detected: {next_cursor!r}"
                    )
                seen_cursors.add(next_cursor)
                cursor = next_cursor
            else:
                cursor = None
        return collected

    def _parse_issue_node(self, raw: dict[str, Any]) -> IssueNode:
        number = int(raw["number"])

        labels_conn = raw.get("labels") or {}
        label_nodes = _safe_nodes(labels_conn)
        labels_pi = (
            labels_conn.get("pageInfo") or {} if isinstance(labels_conn, dict) else {}
        )
        if labels_pi.get("hasNextPage") and labels_pi.get("endCursor"):
            label_nodes.extend(
                self._paginate_inner_connection(
                    number, "labels", str(labels_pi["endCursor"])
                )
            )
        labels = [str(n["name"]) for n in label_nodes if n.get("name")]

        bb_conn = raw.get("blockedBy") or {}
        bb_nodes = _safe_nodes(bb_conn)
        bb_pi = bb_conn.get("pageInfo") or {} if isinstance(bb_conn, dict) else {}
        if bb_pi.get("hasNextPage") and bb_pi.get("endCursor"):
            bb_nodes.extend(
                self._paginate_inner_connection(
                    number, "blockedBy", str(bb_pi["endCursor"])
                )
            )
        blocked_by = [_parse_issue_ref(n) for n in bb_nodes if _has_valid_number(n)]

        bk_conn = raw.get("blocking") or {}
        bk_nodes = _safe_nodes(bk_conn)
        bk_pi = bk_conn.get("pageInfo") or {} if isinstance(bk_conn, dict) else {}
        if bk_pi.get("hasNextPage") and bk_pi.get("endCursor"):
            bk_nodes.extend(
                self._paginate_inner_connection(
                    number, "blocking", str(bk_pi["endCursor"])
                )
            )
        blocking = [_parse_issue_ref(n) for n in bk_nodes if _has_valid_number(n)]

        sub_conn = raw.get("subIssues") or {}
        sub_nodes = _safe_nodes(sub_conn)
        sub_pi = sub_conn.get("pageInfo") or {} if isinstance(sub_conn, dict) else {}
        if sub_pi.get("hasNextPage") and sub_pi.get("endCursor"):
            sub_nodes.extend(
                self._paginate_inner_connection(
                    number, "subIssues", str(sub_pi["endCursor"])
                )
            )
        sub_issues = [_parse_issue_ref(n) for n in sub_nodes if _has_valid_number(n)]

        assignees = [
            str(n["login"]) for n in _safe_nodes(raw.get("assignees")) if n.get("login")
        ]

        parent_raw = raw.get("parent")
        parent = _parse_issue_ref(parent_raw) if _has_valid_number(parent_raw) else None

        sub_summary_raw = raw.get("subIssuesSummary")
        sub_summary = sub_summary_raw if isinstance(sub_summary_raw, dict) else {}
        dep_summary_raw = raw.get("issueDependenciesSummary")
        dep_summary = dep_summary_raw if isinstance(dep_summary_raw, dict) else {}
        comments = [_parse_comment(c) for c in _safe_nodes(raw.get("comments"))]

        return IssueNode(
            id=str(raw.get("id") or ""),
            number=number,
            title=str(raw.get("title") or ""),
            state=str(raw.get("state") or "OPEN").upper(),
            updated_at=str(raw.get("updatedAt") or ""),
            url=str(raw.get("url") or ""),
            body=str(raw.get("body") or ""),
            state_reason=raw.get("stateReason"),
            labels=labels,
            assignees=assignees,
            blocked_by=blocked_by,
            blocking=blocking,
            parent=parent,
            sub_issues=sub_issues,
            sub_issues_total=_safe_int(sub_summary.get("total"), len(sub_issues)),
            sub_issues_completed=_safe_int(
                sub_summary.get("completed"), sum(1 for s in sub_issues if s.is_closed)
            ),
            deps_open_blocked_by=_safe_int(
                dep_summary.get("blockedBy"), sum(1 for b in blocked_by if b.is_open)
            ),
            deps_open_blocking=_safe_int(
                dep_summary.get("blocking"), sum(1 for b in blocking if b.is_open)
            ),
            deps_total_blocked_by=_safe_int(
                dep_summary.get("totalBlockedBy"), len(blocked_by)
            ),
            deps_total_blocking=_safe_int(
                dep_summary.get("totalBlocking"), len(blocking)
            ),
            comments=comments,
        )

    def fetch_all_labels(self) -> dict[str, LabelRef]:
        """Fetch all repository labels (with GraphQL LA_... node IDs) via manual cursor pagination."""
        labels: dict[str, LabelRef] = {}
        seen_cursors: set[str] = set()
        cursor: str | None = None
        while True:
            data = self.execute(
                LABELS_PAGE_QUERY,
                {"owner": self.owner, "name": self.name, "endCursor": cursor},
            )
            repo_obj = data.get("repository") or {}
            conn = repo_obj.get("labels") or {}
            for node in _safe_nodes(conn):
                if node.get("name") and node.get("id"):
                    ref = LabelRef(
                        id=str(node["id"]),
                        name=str(node["name"]),
                        color=str(node.get("color") or ""),
                        description=str(node.get("description") or ""),
                    )
                    labels[ref.name] = ref
            page_info = conn.get("pageInfo") or {}
            if page_info.get("hasNextPage") and page_info.get("endCursor"):
                next_cursor = str(page_info["endCursor"])
                if next_cursor in seen_cursors:
                    raise GraphQLError(
                        f"Pagination cursor cycle detected: {next_cursor!r}"
                    )
                seen_cursors.add(next_cursor)
                cursor = next_cursor
            else:
                break
        return labels

    def fetch_open_pull_requests(self) -> dict[int, dict[str, Any]]:
        """Fetch open pull requests (for P0.7 / P3.2 draft PR triage)."""
        prs: dict[int, dict[str, Any]] = {}
        seen_cursors: set[str] = set()
        cursor: str | None = None
        while True:
            data = self.execute(
                OPEN_PRS_PAGE_QUERY,
                {"owner": self.owner, "name": self.name, "endCursor": cursor},
            )
            repo_obj = data.get("repository") or {}
            conn = repo_obj.get("pullRequests") or {}
            for node in _safe_nodes(conn):
                if not _has_valid_number(node):
                    continue
                num = int(node["number"])
                prs[num] = {
                    "id": str(node.get("id") or ""),
                    "number": num,
                    "title": str(node.get("title") or ""),
                    "state": str(node.get("state") or "OPEN").upper(),
                    "is_draft": bool(node.get("isDraft", False)),
                    "updated_at": str(node.get("updatedAt") or ""),
                    "url": str(node.get("url") or ""),
                    "labels": [
                        str(l["name"])
                        for l in _safe_nodes(node.get("labels"))
                        if l.get("name")
                    ],
                }
            page_info = conn.get("pageInfo") or {}
            if page_info.get("hasNextPage") and page_info.get("endCursor"):
                next_cursor = str(page_info["endCursor"])
                if next_cursor in seen_cursors:
                    raise GraphQLError(
                        f"Pagination cursor cycle detected: {next_cursor!r}"
                    )
                seen_cursors.add(next_cursor)
                cursor = next_cursor
            else:
                break
        return prs

    def fetch_labels_for_numbers(
        self,
        numbers: Sequence[int],
        chunk_size: int = 50,
    ) -> dict[int, list[str]]:
        """Fetch ONLY the label names for specific issues via aliased batched queries.

        Relation-ref labels are fetched this way — never inside the page query:
        nesting `labels(first: 100)` under the page query's 100-issue x 100-ref
        connections exceeds GitHub's 500,000 possible-node limit. One aliased
        chunk here costs ~chunk_size x 100 possible nodes.
        """
        unique = sorted({int(n) for n in numbers})
        fetched: dict[int, list[str]] = {}
        for idx in range(0, len(unique), chunk_size):
            batch = unique[idx : idx + chunk_size]
            selections = [
                f"i{n}: issue(number: {n}) {{ labels(first: 100) {{ nodes {{ name }} }} }}"
                for n in batch
            ]
            query = (
                "query ($owner: String!, $name: String!) {\n"
                "  repository(owner: $owner, name: $name) {\n"
                + "\n".join(selections)
                + "\n  }\n}"
            )
            data = self.execute(query, {"owner": self.owner, "name": self.name})
            repo_obj = data.get("repository") or {}
            for n in batch:
                raw = repo_obj.get(f"i{n}")
                if isinstance(raw, dict):
                    fetched[n] = [
                        str(node["name"])
                        for node in _safe_nodes(raw.get("labels"))
                        if node.get("name")
                    ]
        return fetched

    def fetch_open_issues(
        self,
        include_pull_requests: bool = False,
        enrich_ref_labels: bool = True,
    ) -> GraphSnapshot:
        """Fetch ALL open issues + all repository labels with zero truncation.

        With `enrich_ref_labels`, endpoints that appear only as relation refs
        (typically CLOSED sub-issues / blockers / parents) get their labels via
        targeted `fetch_labels_for_numbers` calls, so planners and the executor
        can evaluate the safety guards on the SPECIFIC endpoint an action acts
        on. A failure of the enrichment fetch propagates (fail-closed): planning
        against unknown endpoint labels would silently treat protected endpoints
        as unprotected.
        """
        issues: dict[int, IssueNode] = {}
        seen_cursors: set[str] = set()
        cursor: str | None = None
        while True:
            data = self.execute(
                OPEN_ISSUES_PAGE_QUERY,
                {"owner": self.owner, "name": self.name, "endCursor": cursor},
            )
            repo_obj = data.get("repository") or {}
            conn = repo_obj.get("issues") or {}
            for raw in _safe_nodes(conn):
                if not _has_valid_number(raw):
                    continue
                node = self._parse_issue_node(raw)
                issues[node.number] = node
            page_info = conn.get("pageInfo") or {}
            if page_info.get("hasNextPage") and page_info.get("endCursor"):
                next_cursor = str(page_info["endCursor"])
                if next_cursor in seen_cursors:
                    raise GraphQLError(
                        f"Pagination cursor cycle detected: {next_cursor!r}"
                    )
                seen_cursors.add(next_cursor)
                cursor = next_cursor
            else:
                break

        labels = self.fetch_all_labels()
        prs = self.fetch_open_pull_requests() if include_pull_requests else {}
        snapshot = GraphSnapshot(
            repo=self.repo,
            captured_at_utc=utc_now_iso(),
            issues=issues,
            labels_by_name=labels,
            pull_requests=prs,
        )
        if enrich_ref_labels:
            ref_only_numbers = snapshot.referenced_numbers_not_in_snapshot()
            if ref_only_numbers:
                snapshot.enrich_ref_labels(
                    self.fetch_labels_for_numbers(ref_only_numbers)
                )
        return snapshot

    def fetch_issues_by_numbers(
        self,
        numbers: Sequence[int],
        include_comments: bool = False,
        chunk_size: int = 20,
    ) -> dict[int, IssueNode]:
        """Fetch specific issues (open or closed) via aliased batched GraphQL queries."""
        unique = sorted({int(n) for n in numbers})
        fetched: dict[int, IssueNode] = {}
        comments_block = (
            "comments(last: 5) { nodes { id createdAt body author { login } } }"
            if include_comments
            else ""
        )
        for idx in range(0, len(unique), chunk_size):
            batch = unique[idx : idx + chunk_size]
            selections = []
            for n in batch:
                selections.append(
                    f"""
                    i{n}: issue(number: {n}) {{
                      id number title state stateReason updatedAt url body
                      assignees(first: 20) {{ nodes {{ login }} }}
                      labels(first: 100) {{ pageInfo {{ hasNextPage endCursor }} nodes {{ id name }} }}
                      blockedBy(first: 100) {{ pageInfo {{ hasNextPage endCursor }} nodes {{ id number state title closedAt }} }}
                      blocking(first: 100) {{ pageInfo {{ hasNextPage endCursor }} nodes {{ id number state title closedAt }} }}
                      parent {{ id number state title }}
                      subIssues(first: 100) {{ pageInfo {{ hasNextPage endCursor }} nodes {{ id number state title closedAt }} }}
                      subIssuesSummary {{ total completed percentCompleted }}
                      issueDependenciesSummary {{ blockedBy blocking totalBlockedBy totalBlocking }}
                      {comments_block}
                    }}
                    """
                )
            query = (
                "query ($owner: String!, $name: String!) {\n"
                "  repository(owner: $owner, name: $name) {\n"
                + "\n".join(selections)
                + "\n  }\n}"
            )
            data = self.execute(query, {"owner": self.owner, "name": self.name})
            repo_obj = data.get("repository") or {}
            for n in batch:
                raw = repo_obj.get(f"i{n}")
                if _has_valid_number(raw):
                    fetched[n] = self._parse_issue_node(raw)
        return fetched

    def fetch_comments_for_issues(
        self,
        numbers: Sequence[int],
        last: int = 5,
        chunk_size: int = 20,
    ) -> dict[int, list[CommentRef]]:
        """On-demand batched `comments(last: N)` fetcher with null-safe author handling."""
        unique = sorted({int(n) for n in numbers})
        comments_by_issue: dict[int, list[CommentRef]] = {}
        for idx in range(0, len(unique), chunk_size):
            batch = unique[idx : idx + chunk_size]
            selections = [
                f"i{n}: issue(number: {n}) {{ comments(last: {int(last)}) {{ nodes {{ id createdAt body author {{ login }} }} }} }}"
                for n in batch
            ]
            query = (
                "query ($owner: String!, $name: String!) {\n"
                "  repository(owner: $owner, name: $name) {\n"
                + "\n".join(selections)
                + "\n  }\n}"
            )
            data = self.execute(query, {"owner": self.owner, "name": self.name})
            repo_obj = data.get("repository") or {}
            for n in batch:
                raw = repo_obj.get(f"i{n}")
                if isinstance(raw, dict):
                    comments_by_issue[n] = [
                        _parse_comment(c) for c in _safe_nodes(raw.get("comments"))
                    ]
                else:
                    comments_by_issue[n] = []
        return comments_by_issue

    # ---- Verified GA Mutations ----

    def add_blocked_by(
        self, blocked_issue_id: str, blocking_issue_id: str
    ) -> dict[str, Any]:
        return self.execute(
            ADD_BLOCKED_BY_MUTATION,
            {"issueId": blocked_issue_id, "blockingIssueId": blocking_issue_id},
        )

    def remove_blocked_by(
        self, blocked_issue_id: str, blocking_issue_id: str
    ) -> dict[str, Any]:
        return self.execute(
            REMOVE_BLOCKED_BY_MUTATION,
            {"issueId": blocked_issue_id, "blockingIssueId": blocking_issue_id},
        )

    def add_sub_issue(
        self,
        parent_issue_id: str,
        sub_issue_id: str,
        replace_parent: bool = False,
    ) -> dict[str, Any]:
        return self.execute(
            ADD_SUB_ISSUE_MUTATION,
            {
                "issueId": parent_issue_id,
                "subIssueId": sub_issue_id,
                "replaceParent": bool(replace_parent),
            },
        )

    def remove_sub_issue(
        self, parent_issue_id: str, sub_issue_id: str
    ) -> dict[str, Any]:
        return self.execute(
            REMOVE_SUB_ISSUE_MUTATION,
            {"issueId": parent_issue_id, "subIssueId": sub_issue_id},
        )

    def add_labels(self, issue_id: str, label_ids: Sequence[str]) -> dict[str, Any]:
        ids = [str(x) for x in label_ids if str(x)]
        if not ids:
            raise ValueError("add_labels requires at least one non-empty label ID")
        return self.execute(
            ADD_LABELS_MUTATION,
            {"labelableId": issue_id, "labelIds": ids},
        )

    def remove_labels(self, issue_id: str, label_ids: Sequence[str]) -> dict[str, Any]:
        ids = [str(x) for x in label_ids if str(x)]
        if not ids:
            raise ValueError("remove_labels requires at least one non-empty label ID")
        return self.execute(
            REMOVE_LABELS_MUTATION,
            {"labelableId": issue_id, "labelIds": ids},
        )

    def add_comment(self, subject_id: str, body: str) -> dict[str, Any]:
        if not body.strip():
            raise ValueError("add_comment requires a non-empty comment body")
        return self.execute(
            ADD_COMMENT_MUTATION,
            {"subjectId": subject_id, "body": body},
        )

    def close_issue(
        self, issue_id: str, state_reason: str = "COMPLETED"
    ) -> dict[str, Any]:
        reason = state_reason.upper()
        if reason not in VALID_CLOSE_REASONS:
            raise ValueError(
                f"Invalid close state_reason {state_reason!r}; must be one of {sorted(VALID_CLOSE_REASONS)}"
            )
        return self.execute(
            CLOSE_ISSUE_MUTATION,
            {"issueId": issue_id, "stateReason": reason},
        )
