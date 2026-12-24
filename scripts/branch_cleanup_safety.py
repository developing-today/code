#!/usr/bin/env python3
"""Fail-closed safety helpers for .github/workflows/branch-cleanup.yml (#24427).

Argument contract: `validate-open-prs --input FILE --limit N` validates a
complete JSON array and emits its heads/bases; `delete-branch --branch NAME
--expected-sha SHA [--delete]` is report-only by default and, only with
--delete, asks origin to delete the ref if it still equals SHA. All arguments
are parsed before file reads or subprocesses. Exit 2 is usage/input error; exit
1 means the open-PR result reached its ceiling or a conditional delete failed.
"""

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

SHA_RE = re.compile(r"[0-9a-f]{40}")


class SafetyError(Exception):
    """An input or safety condition prevents branch cleanup from continuing."""


class Parser(argparse.ArgumentParser):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, allow_abbrev=False, **kwargs)


def positive_int(value):
    try:
        parsed = int(value)
    except ValueError as exc:
        raise argparse.ArgumentTypeError("must be a positive integer") from exc
    if parsed < 1:
        raise argparse.ArgumentTypeError("must be a positive integer")
    return parsed


def build_parser():
    parser = Parser(prog="branch_cleanup_safety.py")
    subparsers = parser.add_subparsers(
        dest="command", required=True, parser_class=Parser
    )

    open_prs = subparsers.add_parser("validate-open-prs")
    open_prs.add_argument("--input", required=True, help="gh pr list JSON file")
    open_prs.add_argument("--limit", required=True, type=positive_int)

    delete = subparsers.add_parser("delete-branch")
    delete.add_argument("--branch", required=True)
    delete.add_argument("--expected-sha", required=True)
    delete.add_argument(
        "--delete",
        action="store_true",
        help="perform the conditional remote deletion (default: report only)",
    )
    return parser


def validate_open_prs(path, limit):
    """Return protected heads/bases, refusing uncertain or malformed lists."""
    entries = json.loads(Path(path).read_text(encoding="utf-8"))
    if not isinstance(entries, list):
        raise TypeError("open PR result must be a JSON array")
    if len(entries) >= limit:
        raise SafetyError(
            f"open PR result reached configured ceiling {limit}; refusing cleanup"
        )

    heads = []
    bases = []
    for index, entry in enumerate(entries, start=1):
        if not isinstance(entry, dict):
            raise TypeError(f"open PR entry {index} must be an object")
        head = entry.get("headRefName")
        base = entry.get("baseRefName")
        if not isinstance(head, str) or not head:
            raise ValueError(f"open PR entry {index} has no headRefName")
        if not isinstance(base, str) or not base:
            raise ValueError(f"open PR entry {index} has no baseRefName")
        heads.append(head)
        bases.append(base)
    return {"heads": heads, "bases": bases}


def delete_branch(branch, expected_sha, live=False):
    """Delete origin/branch only if it still points at the inspected SHA."""
    if SHA_RE.fullmatch(expected_sha) is None:
        raise ValueError("expected SHA must be a full 40-character lowercase commit ID")
    ref = f"refs/heads/{branch}"
    check = subprocess.run(["git", "check-ref-format", ref], check=False)
    if check.returncode != 0:
        raise ValueError(f"invalid branch name: {branch!r}")

    if not live:
        print(f"WOULD-DELETE: {branch} at {expected_sha}")
        return 0

    result = subprocess.run(
        [
            "git",
            "push",
            f"--force-with-lease={ref}:{expected_sha}",
            "origin",
            f":{ref}",
        ],
        check=False,
    )
    return result.returncode


def main(argv=None):
    args = build_parser().parse_args(argv)
    try:
        if args.command == "validate-open-prs":
            result = validate_open_prs(args.input, args.limit)
            print(json.dumps(result, separators=(",", ":")))
            return 0
        if args.command == "delete-branch":
            return delete_branch(args.branch, args.expected_sha, live=args.delete)
    except SafetyError as exc:
        print(f"branch-cleanup-safety: {exc}", file=sys.stderr)
        return 1
    except (OSError, json.JSONDecodeError, TypeError, ValueError) as exc:
        print(f"branch-cleanup-safety: {exc}", file=sys.stderr)
        return 2
    return 2


if __name__ == "__main__":
    sys.exit(main())
