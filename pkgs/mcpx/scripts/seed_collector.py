#!/usr/bin/env python3
"""Helpers for the mcpx seed collector workflow.

Command-line contract (parsed strictly before file access):
  seed_collector.py flatten-pages --input FILE --output FILE
  seed_collector.py merge-records --previous DIR --current DIR --new DIR --destination DIR
"""

from __future__ import annotations

import argparse
import json
import shutil
from pathlib import Path
from typing import Any, Sequence


def flatten_run_pages(pages: Any) -> list[dict[str, Any]]:
    """Flatten all GitHub workflow-run API pages without truncation.

    Oracle: every run in every page returned by `gh api --paginate` is
    included exactly once, in page order.
    """
    if not isinstance(pages, list):
        raise ValueError("paginated run response must be an array of pages")

    runs: list[dict[str, Any]] = []
    for page_number, page in enumerate(pages, start=1):
        if not isinstance(page, dict) or not isinstance(page.get("workflow_runs"), list):
            raise ValueError(f"page {page_number} has no workflow_runs array")
        for run_number, run in enumerate(page["workflow_runs"], start=1):
            if not isinstance(run, dict):
                raise ValueError(f"page {page_number} run {run_number} is not an object")
            runs.append(run)
    return runs


def merge_seed_records(
    previous: Path, current: Path, new: Path, destination: Path
) -> None:
    """Union seed JSON files from the old bot branch, main, and this batch.

    Existing destination files are never replaced. That makes an update
    additive and preserves the first available copy of a seed record.
    Only regular JSON files are copied; symlinks are not followed.
    """
    sources = (previous, current, new)
    for source in sources:
        if not source.is_dir():
            raise ValueError(f"seed source directory does not exist: {source}")
    destination.mkdir(parents=True, exist_ok=True)

    for source in sources:
        for record in sorted(source.rglob("*.json")):
            if record.is_symlink() or not record.is_file():
                continue
            relative = record.relative_to(source)
            target = destination / relative
            if target.exists():
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(record, target)


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)

    flatten = commands.add_parser("flatten-pages")
    flatten.add_argument("--input", required=True)
    flatten.add_argument("--output", required=True)

    merge = commands.add_parser("merge-records")
    merge.add_argument("--previous", required=True)
    merge.add_argument("--current", required=True)
    merge.add_argument("--new", required=True)
    merge.add_argument("--destination", required=True)
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = _parser().parse_args(argv)
    if args.command == "flatten-pages":
        pages = json.loads(Path(args.input).read_text(encoding="utf-8"))
        runs = flatten_run_pages(pages)
        Path(args.output).write_text(json.dumps(runs) + "\n", encoding="utf-8")
        return 0

    merge_seed_records(
        Path(args.previous),
        Path(args.current),
        Path(args.new),
        Path(args.destination),
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
