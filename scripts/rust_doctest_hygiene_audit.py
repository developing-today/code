#!/usr/bin/env python3
"""Audit Rust doctests for merged-doctest / fence hygiene (#27186).

Rules:
- Bare `ignore` fences are violations: an example that should compile
  but not run is `no_run`; one that must not compile is `compile_fail`;
  non-Rust illustration is `text`. `ignore` silently rots.
- Rust 2024 merged doctests share one crate per library, so examples
  that mutate process-global state (env vars, cwd, statics) can leak
  into sibling examples. Those need the `standalone_crate` fence
  attribute; flagging them here is the audit, fixing is per-example.

Only doc comments (/// and //!) are scanned; plain // comments and
markdown files are out of scope.
"""

from __future__ import annotations

import os
import re
import sys

FENCE_RE = re.compile(r"^[ \t]*(?:/// |//! |///|//!)[ \t]*```(?P<info>[^`]*)$")
DOC_LINE_RE = re.compile(r"^[ \t]*(?:/// |//! |///|//!)(?P<body>.*)$")
GLOBAL_STATE_PATTERNS = (
    re.compile(r"\benv::set_var\b"),
    re.compile(r"\benv::remove_var\b"),
    re.compile(r"\bset_current_dir\b"),
    re.compile(r"\bstatic\s+mut\b"),
    re.compile(r"\blazy_static!"),
    re.compile(r"\bOnceLock\b.*\bset\s*\("),
)
SKIP_DIRS = {".git", "target", "node_modules"}


def parse_fence_info(info):
    """Split a fence info string into (language, attributes set)."""
    parts = [p.strip() for p in info.replace(",", " ").split() if p.strip()]
    if not parts:
        return "", set()
    return parts[0], set(parts[1:])


def audit_text(text, path="<text>"):
    """Return doctest records: path, line, language, attrs, violations."""
    records = []
    lines = text.splitlines()
    index = 0
    while index < len(lines):
        fence = FENCE_RE.match(lines[index])
        if not fence:
            index += 1
            continue
        language, attrs = parse_fence_info(fence.group("info"))
        start_line = index + 1
        body = []
        index += 1
        while index < len(lines):
            doc = DOC_LINE_RE.match(lines[index])
            if doc and doc.group("body").strip() == "```":
                break
            if doc:
                body.append(doc.group("body"))
            index += 1
        index += 1  # skip closing fence (or EOF)
        body_text = "\n".join(body)
        violations = []
        if language == "ignore" or "ignore" in attrs:
            violations.append(
                "bare ignore fence: use no_run, compile_fail, or text"
            )
        is_rust = language in ("rust", "") or "rust" in attrs
        if is_rust and "standalone_crate" not in attrs:
            for pattern in GLOBAL_STATE_PATTERNS:
                if pattern.search(body_text):
                    violations.append(
                        "mutates process-global state ({}) without "
                        "standalone_crate under merged doctests".format(
                            pattern.pattern
                        )
                    )
                    break
        records.append(
            {
                "path": path,
                "line": start_line,
                "language": language,
                "attrs": sorted(attrs),
                "violations": violations,
            }
        )
    return records


def audit(root):
    records = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        for name in sorted(filenames):
            if not name.endswith(".rs"):
                continue
            path = os.path.join(dirpath, name)
            with open(path, encoding="utf-8", errors="replace") as handle:
                records.extend(
                    audit_text(handle.read(), os.path.relpath(path, root))
                )
    violations = [r for r in records if r["violations"]]
    return {"doctests": records, "violations": violations}


def main(argv):
    root = argv[1] if len(argv) > 1 else "."
    report = audit(root)
    print(
        "doctests: total={} violations={}".format(
            len(report["doctests"]), len(report["violations"])
        )
    )
    for record in report["violations"]:
        for violation in record["violations"]:
            print(
                "VIOLATION {path}:{line} ```{language} {attrs}: {msg}".format(
                    msg=violation, **record
                )
            )
    return 1 if report["violations"] else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
