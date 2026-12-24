#!/usr/bin/env python3
"""Enforce #[should_panic(expected = "...")] / #[ignore = "reason"] hygiene (#27160).

Bare #[should_panic] passes on any panic, masking unrelated failures; bare
#[ignore] defers a test with no recorded reason. This checker scans Rust
sources and fails, naming file:line, on either bare form. Comments and
string literals are blanked first so mentions in docs/strings do not count.

Usage: check_rust_test_hygiene.py [path ...]   (default: repo root)
Exit 0 = clean, 1 = violations found, 2 = usage/io error.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

BARE = re.compile(r"#\[\s*(should_panic|ignore)\s*\]")
SKIP_DIRS = {".git", "target", "node_modules"}


def blank_comments_and_strings(src: str) -> str:
    """Replace comment/string contents with spaces, preserving newlines."""
    out = list(src)
    i, n = 0, len(src)
    while i < n:
        if src.startswith("//", i):
            j = src.find("\n", i)
            j = n if j < 0 else j
            for k in range(i, j):
                out[k] = " "
            i = j
        elif src.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if src.startswith("/*", j):
                    depth += 1
                    j += 2
                elif src.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            for k in range(i, min(j, n)):
                if out[k] != "\n":
                    out[k] = " "
            i = j
        elif src[i] == '"':
            j = i + 1
            while j < n:
                if src[j] == "\\":
                    j += 2
                    continue
                if src[j] == '"':
                    j += 1
                    break
                j += 1
            for k in range(i, min(j, n)):
                if out[k] != "\n":
                    out[k] = " "
            i = j
        else:
            i += 1
    return "".join(out)


def violations_in(path: Path) -> list[str]:
    text = blank_comments_and_strings(
        path.read_text(encoding="utf-8", errors="replace")
    )
    found = []
    for m in BARE.finditer(text):
        line = text.count("\n", 0, m.start()) + 1
        found.append(
            f"{path}:{line}: bare #[{m.group(1)}] — add "
            + ('expected = "..."' if m.group(1) == "should_panic" else '= "reason"')
        )
    return found


def rust_files(roots: list[Path]):
    for root in roots:
        if root.is_file():
            if root.suffix == ".rs":
                yield root
            continue
        for p in sorted(root.rglob("*.rs")):
            if not SKIP_DIRS.intersection(p.parts):
                yield p


def main(argv: list[str]) -> int:
    roots = [Path(a) for a in argv] or [Path(__file__).resolve().parents[1]]
    missing = [str(r) for r in roots if not r.exists()]
    if missing:
        print(f"no such path: {', '.join(missing)}", file=sys.stderr)
        return 2
    all_violations: list[str] = []
    scanned = 0
    for f in rust_files(roots):
        scanned += 1
        all_violations.extend(violations_in(f))
    for v in all_violations:
        print(v)
    print(
        f"rust test hygiene: {scanned} files scanned, {len(all_violations)} violations"
    )
    return 1 if all_violations else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
