"""Read-only GraphQL issue fetcher, offline fixture loader, and Mermaid DAG emitter.

Uses only Python 3.12 stdlib (`json`, `subprocess`, `dataclasses`, `pathlib`, `re`).
Live mode invokes `gh api graphql --input -` strictly read-only with cursor pagination.
"""

from __future__ import annotations

from dataclasses import dataclass
import json
from pathlib import Path
import re
import subprocess
from typing import Any

LIVE_ISSUES_GRAPHQL_QUERY = """
query($owner: String!, $name: String!, $cursor: String) {
  repository(owner: $owner, name: $name) {
    issues(states: OPEN, first: 100, after: $cursor, orderBy: {field: CREATED_AT, direction: ASC}) {
      pageInfo {
        hasNextPage
        endCursor
      }
      nodes {
        number
        title
        state
        url
        labels(first: 50) {
          nodes {
            name
          }
        }
        blockedBy(first: 50) {
          nodes {
            number
            state
          }
        }
        parent {
          number
          state
        }
      }
    }
  }
}
""".strip()

_PRIORITY_ORDER = (
    "priority/critical",
    "priority/high",
    "priority/normal",
    "priority/low",
)

_REPO_SLUG_RE = re.compile(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")


@dataclass(frozen=True)
class IssueNode:
    """Normalized representation of a GitHub issue for map/DAG rendering."""

    number: int
    title: str
    state: str
    labels: tuple[str, ...]
    blocked_by: tuple[int, ...]
    parent: int | None = None
    url: str | None = None


def _normalize_issue_dict(raw: dict[str, Any]) -> IssueNode:
    """Convert either flat fixture JSON or GitHub GraphQL issue node into IssueNode."""
    number = int(raw["number"])
    title = str(raw.get("title", "")).strip()
    state = str(raw.get("state", "OPEN")).upper()

    raw_labels = raw.get("labels", [])
    if isinstance(raw_labels, dict):
        label_nodes = raw_labels.get("nodes") or []
        labels = tuple(
            sorted(
                str(item["name"])
                for item in label_nodes
                if isinstance(item, dict) and item.get("name")
            )
        )
    else:
        labels = tuple(sorted(str(item) for item in raw_labels if item))

    raw_blocked = raw.get("blocked_by")
    if raw_blocked is None:
        raw_blocked = raw.get("blockedBy", [])
    blocked_nums: list[int] = []
    if isinstance(raw_blocked, dict):
        for item in raw_blocked.get("nodes") or []:
            if isinstance(item, dict) and item.get("number") is not None:
                if str(item.get("state", "OPEN")).upper() == "OPEN":
                    blocked_nums.append(int(item["number"]))
    elif isinstance(raw_blocked, list):
        for item in raw_blocked:
            if isinstance(item, dict) and item.get("number") is not None:
                if str(item.get("state", "OPEN")).upper() == "OPEN":
                    blocked_nums.append(int(item["number"]))
            elif isinstance(item, int):
                blocked_nums.append(item)
    blocked_by = tuple(sorted(set(blocked_nums)))

    raw_parent = raw.get("parent")
    parent_num: int | None = None
    if isinstance(raw_parent, dict) and raw_parent.get("number") is not None:
        parent_num = int(raw_parent["number"])
    elif isinstance(raw_parent, int):
        parent_num = raw_parent

    url = str(raw["url"]) if raw.get("url") else None
    return IssueNode(
        number=number,
        title=title,
        state=state,
        labels=labels,
        blocked_by=blocked_by,
        parent=parent_num,
        url=url,
    )


def load_fixture_issues(fixture_path: Path) -> list[IssueNode]:
    """Load issues from an offline JSON fixture (list or `{issues: [...]}` object)."""
    payload = json.loads(fixture_path.read_text(encoding="utf-8"))
    if isinstance(payload, dict) and "issues" in payload:
        items = payload["issues"]
    elif isinstance(payload, list):
        items = payload
    else:
        raise ValueError(
            f"Fixture {fixture_path} must be a JSON array or object with 'issues' list"
        )
    issues = [_normalize_issue_dict(item) for item in items]
    return sorted(issues, key=lambda issue: issue.number)


def fetch_live_issues(repo: str, max_pages: int = 50) -> list[IssueNode]:
    """Fetch open issues read-only via paginated `gh api graphql --input -`."""
    if not _REPO_SLUG_RE.fullmatch(repo):
        raise ValueError(f"--repo must be in 'owner/name' format, got {repo!r}")
    owner, name = repo.split("/", 1)

    issues: list[IssueNode] = []
    seen_cursors: set[str] = set()
    cursor: str | None = None

    for _ in range(max_pages):
        request_body = json.dumps(
            {
                "query": LIVE_ISSUES_GRAPHQL_QUERY,
                "variables": {
                    "owner": owner,
                    "name": name,
                    "cursor": cursor,
                },
            }
        )
        proc = subprocess.run(
            ["gh", "api", "graphql", "--input", "-"],
            input=request_body,
            text=True,
            encoding="utf-8",
            capture_output=True,
            check=False,
        )
        if proc.returncode != 0:
            detail = (proc.stderr or proc.stdout).strip()
            raise RuntimeError(
                f"gh api graphql failed (exit {proc.returncode}): {detail}"
            )

        data = json.loads(proc.stdout)
        if data.get("errors"):
            raise RuntimeError(f"GraphQL errors: {data['errors']}")

        repo_data = (data.get("data") or {}).get("repository") or {}
        conn = repo_data.get("issues") or {}
        for node in conn.get("nodes") or []:
            if isinstance(node, dict):
                issues.append(_normalize_issue_dict(node))

        page_info = conn.get("pageInfo") or {}
        if not page_info.get("hasNextPage"):
            break
        next_cursor = page_info.get("endCursor")
        if not next_cursor or next_cursor in seen_cursors:
            raise RuntimeError(
                f"Pagination cursor loop or missing endCursor detected: {next_cursor!r}"
            )
        seen_cursors.add(next_cursor)
        cursor = str(next_cursor)

    return sorted(issues, key=lambda issue: issue.number)


def filter_issues(
    issues: list[IssueNode],
    labels: list[str] | None = None,
    only_open: bool = True,
) -> list[IssueNode]:
    """Filter issues by state and optional label list (matches any specified label)."""
    label_set = set(labels or [])
    result: list[IssueNode] = []
    for issue in issues:
        if only_open and issue.state != "OPEN":
            continue
        if label_set and not (set(issue.labels) & label_set):
            continue
        result.append(issue)
    return sorted(result, key=lambda item: item.number)


def _escape_unbalanced_backticks(text: str) -> str:
    """Escape backtick runs without a matching closing run inside a single table cell."""
    out: list[str] = []
    idx = 0
    n = len(text)
    while idx < n:
        ch = text[idx]
        if ch == "\\":
            if idx + 1 < n:
                out.append(text[idx : idx + 2])
                idx += 2
            else:
                out.append(ch)
                idx += 1
            continue
        if ch == "`":
            run_start = idx
            while idx < n and text[idx] == "`":
                idx += 1
            run_len = idx - run_start
            search = idx
            close_end = -1
            while search < n:
                if text[search] == "`":
                    c_start = search
                    while search < n and text[search] == "`":
                        search += 1
                    if search - c_start == run_len:
                        close_end = search
                        break
                else:
                    search += 1
            if close_end != -1:
                out.append(text[run_start:close_end])
                idx = close_end
            else:
                out.append("\\`" * run_len)
            continue
        out.append(ch)
        idx += 1
    return "".join(out)


def _escape_md_cell(text: str) -> str:
    """Escape backslashes/pipes/unbalanced backticks and collapse whitespace for table cells."""
    cleaned = re.sub(r"\s+", " ", text.strip())
    escaped = cleaned.replace("\\", "\\\\").replace("|", "\\|")
    return _escape_unbalanced_backticks(escaped)


def _escape_mermaid_label(text: str, max_len: int = 56) -> str:
    """Sanitize and truncate text for a quoted Mermaid flowchart node label."""
    cleaned = re.sub(r"\s+", " ", text.strip())
    cleaned = (
        cleaned.replace("\\", "/")
        .replace('"', "'")
        .replace("`", "'")
        .replace("|", "/")
    )
    cleaned = cleaned.replace("[", "(").replace("]", ")")
    if len(cleaned) > max_len:
        cleaned = cleaned[: max_len - 3].rstrip() + "..."
    return cleaned


def _format_status_priority(labels: tuple[str, ...]) -> str:
    """Extract concise status and priority labels for the Markdown table."""
    priority = next((p for p in _PRIORITY_ORDER if p in labels), "—")
    statuses = [lbl for lbl in labels if lbl.startswith("status/")]
    status_str = ", ".join(statuses) if statuses else "open"
    return f"{status_str} / {priority}"


def render_issue_map_markdown(
    issues: list[IssueNode],
    *,
    title: str = "Issue Map",
    repo: str = "developing-today/code",
) -> str:
    """Render deterministic Markdown issue table + valid fenced Mermaid flowchart TD DAG."""
    ordered = sorted(issues, key=lambda item: item.number)
    issue_by_num = {issue.number: issue for issue in ordered}

    lines: list[str] = [
        f"# {title}",
        "",
        f"Repository: `{repo}` — {len(ordered)} open issue(s).",
        "",
        "| Issue | Title | Status / Priority | Blocked By |",
        "| --- | --- | --- | --- |",
    ]

    if not ordered:
        lines.append("| — | *(no matching open issues)* | — | — |")
    else:
        for issue in ordered:
            issue_ref = f"#{issue.number}"
            safe_title = _escape_md_cell(issue.title)
            status_prio = _escape_md_cell(_format_status_priority(issue.labels))
            if issue.blocked_by:
                blockers = ", ".join(f"#{b}" for b in issue.blocked_by)
            else:
                blockers = "—"
            lines.append(
                f"| {issue_ref} | {safe_title} | {status_prio} | {blockers} |"
            )

    lines.extend(
        [
            "",
            "## Dependency DAG",
            "",
            "```mermaid",
            "flowchart TD",
        ]
    )

    if not ordered:
        lines.append('    EMPTY["No matching open issues"]')
    else:
        for issue in ordered:
            label = _escape_mermaid_label(f"#{issue.number} {issue.title}")
            lines.append(f'    I{issue.number}["{label}"]')

        # Collect deterministic blocker edges (blocker -> blocked issue).
        # Also declare external blocker stub nodes if referenced outside filtered set.
        external_nodes: set[int] = set()
        edges: list[tuple[int, int]] = []
        for issue in ordered:
            for blocker in issue.blocked_by:
                if blocker not in issue_by_num:
                    external_nodes.add(blocker)
                edges.append((blocker, issue.number))

        for ext_num in sorted(external_nodes):
            lines.append(f'    I{ext_num}["#{ext_num} (external blocker)"]')

        for src, dst in sorted(edges):
            lines.append(f"    I{src} --> I{dst}")

    lines.extend(["```", ""])
    return "\n".join(lines)
