#!/usr/bin/env python3
"""Validate all 7 mdBook documentation books and repository doc invariants.

Strict #3352 Operator Script Argument Contract:
  All flags are parsed strictly via `argparse` before any filesystem I/O.
  Unknown flags, invalid `--book` slugs, or stray positional arguments exit 2.

Flags:
  --repo-root <PATH>       Repository root (default: auto-detected 2 levels up)
  --book <SLUG>            Repeatable book filter (atlas, code-book, fleet, id,
                           lab, mcpx, pm-stack). Always loads all 7 books' Pages
                           mount table so cross-book URLs are validated accurately.
  --json                   Emit machine-readable JSON report to stdout.
  --strict-no-baseline     Disable narrow pre-existing upstream allowlists.
  --skip-repo-invariants   Skip pkgs/mcpx/README.md symlink, single
                           doc/agents/priority-playbook.md, and atlas-search
                           section drift checks (for isolated single-book
                           test fixtures).

Exit codes:
  0  All checks passed (0 errors)
  1  One or more validation errors found
  2  CLI argument / usage error (#3352)
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import sys

_SCRIPT_DIR = Path(__file__).resolve().parent
if str(_SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(_SCRIPT_DIR))

from docs_check.books import (  # noqa: E402
    BOOKS,
    BOOKS_BY_SLUG,
    EXTRA_REPO_MARKDOWN_FILES,
    LoadedBook,
    build_pages_url_index,
    get_book_specs,
    load_book,
)
from docs_check.markdown_checks import (  # noqa: E402
    ValidationFinding,
    check_book_markdown,
    check_markdown_file,
    safe_same_path,
)
from docs_check.repo_invariants import check_repo_invariants  # noqa: E402


def _default_repo_root() -> Path:
    return _SCRIPT_DIR.parent.parent


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="check_books.py",
        allow_abbrev=False,
        description=(
            "Validate mdBook book.toml, SUMMARY.md, H1 alignment, relative & "
            "cross-book links, Markdown tables, Mermaid fences, and repo doc invariants."
        ),
    )
    parser.add_argument(
        "--repo-root",
        action="append",
        default=None,
        metavar="PATH",
        help="Repository root directory (default: auto-detected).",
    )
    parser.add_argument(
        "--book",
        action="append",
        dest="books",
        choices=list(BOOKS_BY_SLUG.keys()),
        metavar="SLUG",
        help=(
            "Validate only the specified book slug (repeatable). "
            f"Choices: {', '.join(BOOKS_BY_SLUG.keys())}."
        ),
    )
    parser.add_argument(
        "--json",
        action="append_const",
        const=True,
        default=None,
        dest="as_json",
        help="Emit machine-readable JSON report to stdout.",
    )
    parser.add_argument(
        "--strict-no-baseline",
        action="append_const",
        const=True,
        default=None,
        help="Disable narrow pre-existing upstream baseline allowlists.",
    )
    parser.add_argument(
        "--skip-repo-invariants",
        action="append_const",
        const=True,
        default=None,
        help="Skip repo-wide symlink, priority-playbook, and atlas-search invariants.",
    )
    return parser


def run_validation(
    repo_root: Path,
    *,
    selected_slugs: list[str] | None = None,
    strict_no_baseline: bool = False,
    skip_repo_invariants: bool = False,
) -> dict[str, object]:
    """Execute all configured docs-check validators and return a structured report."""
    repo_resolved = repo_root.resolve()
    selected_specs = get_book_specs(selected_slugs)

    # Always load all 7 books to construct the full cross-book Pages URL map,
    # even when checking a single `--book <slug>`.
    all_loaded: list[LoadedBook] = []
    loaded_by_slug: dict[str, LoadedBook] = {}
    for spec in BOOKS:
        loaded = load_book(repo_resolved, spec)
        all_loaded.append(loaded)
        loaded_by_slug[spec.slug] = loaded

    valid_pages_paths, _ = build_pages_url_index(all_loaded)

    errors: list[ValidationFinding] = []
    baseline_notes: list[ValidationFinding] = []
    anchor_cache: dict[Path, set[str]] = {}
    checked_md_files = 0
    checked_chapters = 0

    for spec in selected_specs:
        loaded = loaded_by_slug[spec.slug]
        for check_name, rel_path, lineno, msg in loaded.errors:
            errors.append(ValidationFinding(check_name, rel_path, lineno, msg))

        checked_chapters += sum(1 for e in loaded.entries if not e.is_draft)
        if loaded.src_dir.is_dir():
            checked_md_files += sum(
                1
                for p in loaded.src_dir.rglob("*.md")
                if not safe_same_path(p, loaded.summary_path)
            )

        errors.extend(
            check_book_markdown(
                loaded,
                repo_resolved,
                valid_pages_paths,
                anchor_cache=anchor_cache,
                strict_no_baseline=strict_no_baseline,
                baseline_notes=baseline_notes,
            )
        )

    # Check standalone repo work-graph Markdown files (e.g. pkgs/bedside-and-away/WORK-GRAPH.md)
    # when running full-repo validation.
    if not selected_slugs:
        for extra_rel in EXTRA_REPO_MARKDOWN_FILES:
            extra_path = repo_resolved / extra_rel
            if extra_path.is_file():
                checked_md_files += 1
                errors.extend(
                    check_markdown_file(
                        extra_path,
                        repo_resolved,
                        valid_pages_paths,
                        anchor_cache=anchor_cache,
                        strict_no_baseline=strict_no_baseline,
                        baseline_notes=baseline_notes,
                    )
                )

    if not skip_repo_invariants:
        errors.extend(check_repo_invariants(repo_resolved))

    return {
        "ok": len(errors) == 0,
        "repo_root": str(repo_resolved),
        "books_checked": [spec.slug for spec in selected_specs],
        "chapters_checked": checked_chapters,
        "markdown_files_checked": checked_md_files,
        "strict_no_baseline": strict_no_baseline,
        "skip_repo_invariants": skip_repo_invariants,
        "error_count": len(errors),
        "baseline_note_count": len(baseline_notes),
        "errors": [item.to_dict() for item in errors],
        "baseline_notes": [item.to_dict() for item in baseline_notes],
        "_error_objects": errors,
        "_baseline_objects": baseline_notes,
    }


def main(argv: list[str] | None = None) -> int:
    parser = build_arg_parser()
    argv = list(sys.argv[1:] if argv is None else argv)
    if any(arg in ("-h", "--help") for arg in argv) and len(argv) != 1:
        parser.error("--help must be the only argument")
    args = parser.parse_args(argv)
    for name in (
        "repo_root",
        "as_json",
        "strict_no_baseline",
        "skip_repo_invariants",
    ):
        values = getattr(args, name)
        if values is not None and len(values) != 1:
            parser.error(f"--{name.replace('_', '-')} must appear at most once")
    if args.books is not None and len(set(args.books)) != len(args.books):
        parser.error("--book slugs must not repeat")
    args.as_json = bool(args.as_json)
    args.strict_no_baseline = bool(args.strict_no_baseline)
    args.skip_repo_invariants = bool(args.skip_repo_invariants)
    if args.repo_root is None:
        args.repo_root = _default_repo_root()
    else:
        root_text = args.repo_root[0]
        if (
            not root_text
            or root_text != root_text.strip()
            or any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in root_text)
        ):
            parser.error("--repo-root must be a non-empty unpadded path")
        args.repo_root = Path(root_text)
    if not args.repo_root.is_dir():
        parser.error(f"--repo-root is not an existing directory: {args.repo_root}")

    report = run_validation(
        args.repo_root,
        selected_slugs=args.books,
        strict_no_baseline=args.strict_no_baseline,
        skip_repo_invariants=args.skip_repo_invariants,
    )
    errors: list[ValidationFinding] = report.pop("_error_objects")  # type: ignore[assignment]
    baseline_notes: list[ValidationFinding] = report.pop("_baseline_objects")  # type: ignore[assignment]

    if args.as_json:
        print(json.dumps(report, indent=2, sort_keys=True))
    else:
        books_list = ", ".join(report["books_checked"])  # type: ignore[arg-type]
        if errors:
            for item in errors:
                print(f"ERROR {item.format_line()}", file=sys.stderr)
            print(
                f"FAIL: {len(errors)} error(s) across books [{books_list}] "
                f"({report['chapters_checked']} chapters, "
                f"{report['markdown_files_checked']} markdown files).",
                file=sys.stderr,
            )
        else:
            for note in baseline_notes:
                print(f"NOTE  {note.format_line()}", file=sys.stderr)
            print(
                f"OK: 0 errors across books [{books_list}] "
                f"({report['chapters_checked']} chapters, "
                f"{report['markdown_files_checked']} markdown files, "
                f"{len(baseline_notes)} upstream baseline note(s))."
            )

    return 0 if not errors else 1


if __name__ == "__main__":
    raise SystemExit(main())
