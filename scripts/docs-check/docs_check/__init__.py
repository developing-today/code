"""Pure Python 3.12 stdlib documentation validation and GraphQL DAG package."""

from __future__ import annotations

from docs_check.books import (
    BOOKS,
    BookSpec,
    LoadedBook,
    SummaryEntry,
    build_pages_url_index,
    get_book_specs,
    load_book,
    parse_summary,
)
from docs_check.graphql_dag import (
    IssueNode,
    fetch_live_issues,
    load_fixture_issues,
    render_issue_map_markdown,
)
from docs_check.markdown_checks import (
    UPSTREAM_H1_ALLOWLIST,
    UPSTREAM_TABLE_ALLOWLIST,
    ValidationFinding,
    check_book_markdown,
    check_markdown_file,
    check_mermaid_fences,
    check_tables,
    extract_first_h1,
    extract_heading_anchors,
)
from docs_check.repo_invariants import check_repo_invariants

__all__ = [
    "BOOKS",
    "BookSpec",
    "IssueNode",
    "LoadedBook",
    "SummaryEntry",
    "UPSTREAM_H1_ALLOWLIST",
    "UPSTREAM_TABLE_ALLOWLIST",
    "ValidationFinding",
    "build_pages_url_index",
    "check_book_markdown",
    "check_markdown_file",
    "check_mermaid_fences",
    "check_repo_invariants",
    "check_tables",
    "extract_first_h1",
    "extract_heading_anchors",
    "fetch_live_issues",
    "get_book_specs",
    "load_book",
    "load_fixture_issues",
    "parse_summary",
    "render_issue_map_markdown",
]
