#!/usr/bin/env python3
"""Generate deterministic Markdown issue-map tables and Mermaid dependency DAGs.

Strict #3352 Operator Script Argument Contract:
  All flags are parsed strictly via `argparse` before any network or filesystem I/O.
  Unknown flags or stray positional arguments exit 2.

Flags:
  --repo <OWNER/NAME>  GitHub repository (default: developing-today/code)
  --label <LABEL>      Repeatable label filter (keeps issues matching any label)
  --title <TITLE>      Top-level Markdown heading (default: "Issue Map")
  --fixture <PATH>     Offline JSON fixture file (zero network / gh calls)
  --output <PATH>      Optional output Markdown path (default: write to stdout)
  --dry-run            Print rendered Markdown to stdout without writing --output

Exit codes:
  0  Successfully rendered (and written if --output given without --dry-run)
  1  Runtime / GraphQL / I/O error
  2  CLI argument / usage error (#3352)
"""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import sys

_SCRIPT_DIR = Path(__file__).resolve().parent
if str(_SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(_SCRIPT_DIR))

from docs_check.graphql_dag import (  # noqa: E402
    fetch_live_issues,
    filter_issues,
    load_fixture_issues,
    render_issue_map_markdown,
)

_REPO_SLUG_RE = re.compile(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")


def _repo_type(raw: str) -> str:
    if not _REPO_SLUG_RE.fullmatch(raw):
        raise argparse.ArgumentTypeError(
            f"--repo must be in 'owner/name' format, got {raw!r}"
        )
    return raw


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="issue_map_gen.py",
        description=(
            "Read-only GraphQL (or offline --fixture) issue-map table and "
            "Mermaid flowchart TD dependency DAG generator."
        ),
    )
    parser.add_argument(
        "--repo",
        type=_repo_type,
        default="developing-today/code",
        help="GitHub repository in owner/name format (default: developing-today/code).",
    )
    parser.add_argument(
        "--label",
        action="append",
        dest="labels",
        default=[],
        metavar="LABEL",
        help="Filter open issues by label (repeatable; matches any provided label).",
    )
    parser.add_argument(
        "--title",
        default="Issue Map",
        help="Top-level Markdown H1 title (default: 'Issue Map').",
    )
    parser.add_argument(
        "--fixture",
        type=Path,
        default=None,
        help="Offline JSON fixture file (disables live `gh api graphql` calls).",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=None,
        help="Optional output Markdown file path (default: stdout).",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Print generated Markdown to stdout without writing --output.",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_arg_parser()
    args = parser.parse_args(argv)

    try:
        if args.fixture is not None:
            raw_issues = load_fixture_issues(args.fixture)
        else:
            raw_issues = fetch_live_issues(args.repo)
        filtered = filter_issues(raw_issues, labels=args.labels, only_open=True)
        rendered = render_issue_map_markdown(
            filtered,
            title=args.title,
            repo=args.repo,
        )
    except Exception as exc:  # noqa: BLE001
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1

    if args.output is not None and not args.dry_run:
        try:
            args.output.parent.mkdir(parents=True, exist_ok=True)
            args.output.write_text(rendered, encoding="utf-8")
        except OSError as exc:
            print(f"ERROR: failed writing {args.output}: {exc}", file=sys.stderr)
            return 1
    else:
        sys.stdout.write(rendered)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
